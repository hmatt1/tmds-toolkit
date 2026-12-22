//! The game's tables, laid out exactly as its patched `ltable.c` lays them out (spec §5.3-5.5), so that iterating
//! array slots then nodes gives the game's `lua_next` order by construction.

use std::collections::HashMap;

/// `MAXBITS` (`ltable.c:42-46`): array candidates are `1..=2^24`; a hash part has at most `2^24` nodes.
pub const MAXBITS: u32 = 24;

/// An interned string (`luaS_newlstr`): equal bytes ⇔ equal id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StrId(pub u32);

/// A table, by creation order (0 = the first NEWTABLE).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableId(pub u32);

/// A Lua value as the evaluator models it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Value {
    #[default]
    Nil,
    Boolean(bool),
    /// fx32 raw value (20.12 fixed point).
    Number(i32),
    String(StrId),
    Table(TableId),
}

impl Value {
    pub fn is_nil(self) -> bool {
        matches!(self, Value::Nil)
    }

    /// `lua_typename` of the value.
    pub fn type_name(self) -> &'static str {
        match self {
            Value::Nil => "nil",
            Value::Boolean(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Table(_) => "table",
        }
    }
}

/// The string hash of `luaS_newlstr` (`lstring.c:74-78`).
pub fn string_hash(s: &[u8]) -> u32 {
    let l = s.len();
    let mut h = l as u32;
    let step = (l >> 5) + 1;
    let mut l1 = l;
    while l1 >= step {
        let byte = s.get(l1 - 1).copied().unwrap_or(0);
        h ^= (h << 5).wrapping_add(h >> 2).wrapping_add(u32::from(byte));
        l1 -= step;
    }
    h
}

/// The string table: bytes and hash per id.
#[derive(Debug, Clone, Default)]
pub struct Strings {
    list: Vec<(Box<[u8]>, u32)>,
    map: HashMap<Box<[u8]>, StrId>,
}

impl Strings {
    pub fn intern(&mut self, s: &[u8]) -> StrId {
        if let Some(&id) = self.map.get(s) {
            return id;
        }
        let id = StrId(u32::try_from(self.list.len()).unwrap_or(u32::MAX));
        self.list.push((s.into(), string_hash(s)));
        self.map.insert(s.into(), id);
        id
    }

    /// Number of distinct strings.
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    pub fn bytes(&self, id: StrId) -> &[u8] {
        self.list
            .get(id.0 as usize)
            .map(|(b, _)| &b[..])
            .unwrap_or(&[])
    }

    pub fn hash(&self, id: StrId) -> u32 {
        self.list.get(id.0 as usize).map(|&(_, h)| h).unwrap_or(0)
    }
}

/// Why a table operation failed (the game would raise an error or behave in a way the model does not reproduce).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TableError {
    #[error("table index is nil")]
    NilKey,
    #[error("a {0} key is hashed by address in the game, which is not reproducible")]
    UnhashableKey(&'static str),
    #[error("table overflow (hash part 2^{0} > 2^24 nodes)")]
    Overflow(u32),
    #[error("table allocation limit exceeded ({0} cells)")]
    Budget(usize),
    #[error("work limit exceeded ({0} units)")]
    Work(usize),
    #[error("internal table invariant broken: {0}")]
    Internal(&'static str),
}

/// Bounds the total number of array slots + nodes alive across all tables (`used`/`max`), and the work done
/// (`work`/`max_work`): one unit per instruction, SETLIST element, hash-chain step, `firstfree` step and slot or
/// node visited, allocated or re-inserted by a rehash.
#[derive(Debug, Clone)]
pub struct Budget {
    pub used: usize,
    pub max: usize,
    pub work: usize,
    pub max_work: usize,
}

impl Budget {
    fn replace(&mut self, old: usize, new: usize) -> Result<(), TableError> {
        let used = self.used.saturating_sub(old).saturating_add(new);
        if used > self.max {
            return Err(TableError::Budget(self.max));
        }
        self.used = used;
        Ok(())
    }

    /// Spends `n` work units; past `max_work` the evaluation fails closed.
    pub(crate) fn charge(&mut self, n: usize) -> Result<(), TableError> {
        self.work = self.work.saturating_add(n);
        if self.work > self.max_work {
            return Err(TableError::Work(self.max_work));
        }
        Ok(())
    }
}

/// Counters for the census (spec §4.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableStats {
    /// `newkey` calls.
    pub new_keys: u64,
    /// `newkey` calls whose main position was taken.
    pub collisions: u64,
    /// `rehash` calls.
    pub rehashes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Node {
    pub key: Value,
    pub val: Value,
    pub next: Option<u32>,
}

/// Where a value lives: an array slot or a node (what `luaH_get`/`luaH_set` return a pointer to).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Array(usize),
    Node(usize),
}

/// One table (`Table`, `lobject.h:289-306`).
#[derive(Debug, Clone)]
pub struct Table {
    array: Vec<Value>,
    /// `2^lsizenode` nodes; with `lsizenode == 0` this one node plays the shared `dummynode`.
    nodes: Vec<Node>,
    lsizenode: u32,
    firstfree: usize,
    /// Set while `resize` re-inserts: a nested rehash would mean the model's sizing is wrong.
    resizing: bool,
}

fn twoto(n: u32) -> usize {
    1usize << n
}

/// `luaO_log2` (`lobject.c:47-71`): `floor(log2(x))`, −1 for 0.
fn log2(x: u32) -> i32 {
    if x == 0 {
        -1
    } else {
        31 - x.leading_zeros() as i32
    }
}

/// `hashnum` (`ltable.c:83-92`, TM): the raw int as a 32-bit float (round to nearest even, spec §8 question 2),
/// plus 1.0f, its bit pattern modulo `(size − 1) | 1`.
fn hashnum(n: i32, size: usize) -> usize {
    let f = (n as f32) + 1.0f32;
    let u = f.to_bits();
    let m = ((size as u32).wrapping_sub(1)) | 1;
    (u % m) as usize
}

/// `arrayindex` (`ltable.c:120-128`): `k` when the key is a whole number `k ≥ 1` with `k − 1 < 2^24`.
fn arrayindex(key: Value) -> Option<u32> {
    if let Value::Number(n) = key {
        let k = n >> 12;
        if k.wrapping_shl(12) == n && k >= 1 && ((k - 1) >> MAXBITS) == 0 {
            return u32::try_from(k).ok();
        }
    }
    None
}

impl Table {
    /// `luaH_new(narray, lnhash)` (`ltable.c:328-341`). The caller has checked the sizes against its limits.
    pub(crate) fn new(
        narray: usize,
        lnhash: u32,
        budget: &mut Budget,
    ) -> Result<Table, TableError> {
        if lnhash > MAXBITS {
            return Err(TableError::Overflow(lnhash));
        }
        let cells = narray.saturating_add(twoto(lnhash));
        budget.charge(cells)?;
        budget.replace(0, cells)?;
        let mut t = Table {
            array: Vec::new(),
            nodes: Vec::new(),
            lsizenode: 0,
            firstfree: 0,
            resizing: false,
        };
        t.array.resize(narray, Value::Nil);
        t.set_node_vector(lnhash);
        Ok(t)
    }

    /// Cells this table holds against the budget.
    pub(crate) fn cells(&self) -> usize {
        self.array.len() + self.nodes.len()
    }

    pub fn array_size(&self) -> usize {
        self.array.len()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// `lsizenode`; 0 means the dummy node.
    pub fn log_node_count(&self) -> u32 {
        self.lsizenode
    }

    /// Entries in `luaH_next` order (`ltable.c:154-171`): non-nil array slots with key `(i+1) << 12`, then nodes
    /// with a non-nil value in node order.
    pub fn entries(&self) -> impl Iterator<Item = (Value, Value)> + '_ {
        let array = self
            .array
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.is_nil())
            .map(|(i, &v)| {
                let k = i32::try_from(i + 1).unwrap_or(i32::MAX);
                (Value::Number(k.wrapping_shl(12)), v)
            });
        let nodes = self
            .nodes
            .iter()
            .filter(|n| !n.val.is_nil())
            .map(|n| (n.key, n.val));
        array.chain(nodes)
    }

    /// Number of entries `entries()` yields. Scans the table (O(array + nodes)): cache it rather than calling it
    /// per frame.
    pub fn len(&self) -> usize {
        self.array.iter().filter(|v| !v.is_nil()).count()
            + self.nodes.iter().filter(|n| !n.val.is_nil()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Node `i` as `(key, value, next)`, for tools that show the layout.
    pub fn node(&self, i: usize) -> Option<(Value, Value, Option<u32>)> {
        self.nodes.get(i).map(|n| (n.key, n.val, n.next))
    }

    pub(crate) fn write(&mut self, slot: Slot, v: Value) {
        match slot {
            Slot::Array(i) => {
                if let Some(s) = self.array.get_mut(i) {
                    *s = v;
                }
            }
            Slot::Node(i) => {
                if let Some(n) = self.nodes.get_mut(i) {
                    n.val = v;
                }
            }
        }
    }

    /// `setnodevector` (`ltable.c:249-270`).
    fn set_node_vector(&mut self, lsize: u32) {
        let size = twoto(lsize);
        self.nodes.clear();
        self.nodes.resize(size, Node::default());
        self.lsizenode = lsize;
        self.firstfree = size - 1;
    }

    fn size(&self) -> usize {
        self.nodes.len()
    }

    /// `luaH_mainposition` (`ltable.c:100-113`).
    fn main_position(&self, key: Value, strs: &Strings) -> Result<usize, TableError> {
        let size = self.size();
        match key {
            Value::Number(n) => Ok(hashnum(n, size)),
            Value::String(s) => Ok((strs.hash(s) as usize) & (size - 1)),
            Value::Boolean(b) => Ok(usize::from(b) & (size - 1)),
            Value::Table(_) => Err(TableError::UnhashableKey("table")),
            Value::Nil => Err(TableError::NilKey),
        }
    }

    fn next_of(&self, i: usize) -> Option<usize> {
        self.nodes.get(i).and_then(|n| n.next).map(|n| n as usize)
    }

    /// Walks a chain from `start` and returns the first node satisfying `hit`, one work unit per node visited.
    /// Chains are bounded by the node count (a longer walk would be a cycle; the game would loop forever).
    fn find_in_chain(
        &self,
        start: usize,
        budget: &mut Budget,
        hit: impl Fn(&Node) -> bool,
    ) -> Result<Option<usize>, TableError> {
        let mut n = Some(start);
        let mut steps = 0usize;
        while let Some(i) = n {
            steps += 1;
            budget.charge(1)?;
            if steps > self.size() + 1 {
                return Err(TableError::Internal("cycle in a hash chain"));
            }
            let node = self
                .nodes
                .get(i)
                .ok_or(TableError::Internal("chain leaves the node vector"))?;
            if hit(node) {
                return Ok(Some(i));
            }
            n = self.next_of(i);
        }
        Ok(None)
    }

    /// `luaH_getnum` (`ltable.c:438-451`), including the TM quirk that also matches the key `k << 24`.
    fn get_num(&self, key: i32, budget: &mut Budget) -> Result<Option<Slot>, TableError> {
        if key >= 1 && (key as usize) <= self.array.len() {
            return Ok(Some(Slot::Array((key - 1) as usize)));
        }
        let nk = key.wrapping_shl(12);
        let quirk = nk.wrapping_shl(12);
        let start = hashnum(nk, self.size());
        Ok(self
            .find_in_chain(
                start,
                budget,
                |n| matches!(n.key, Value::Number(x) if x == nk || x == quirk),
            )?
            .map(Slot::Node))
    }

    /// `luaH_get` (`ltable.c:471-483`): `Some` also for an in-range array slot or a dead node (nil value).
    pub(crate) fn get(
        &self,
        key: Value,
        strs: &Strings,
        budget: &mut Budget,
    ) -> Result<Option<Slot>, TableError> {
        match key {
            Value::Nil => Ok(None),
            Value::Number(n) => {
                let k = n >> 12;
                if k.wrapping_shl(12) == n {
                    self.get_num(k, budget)
                } else {
                    let start = self.main_position(key, strs)?;
                    Ok(self
                        .find_in_chain(start, budget, |x| x.key == key)?
                        .map(Slot::Node))
                }
            }
            // A table key never exists in a modelled table (insertion fails closed), so it is never found.
            Value::Table(_) => Ok(None),
            Value::String(_) | Value::Boolean(_) => {
                let start = self.main_position(key, strs)?;
                Ok(self
                    .find_in_chain(start, budget, |x| x.key == key)?
                    .map(Slot::Node))
            }
        }
    }

    /// `luaH_set` (`ltable.c:486-497`).
    pub(crate) fn set(
        &mut self,
        key: Value,
        strs: &Strings,
        budget: &mut Budget,
        stats: &mut TableStats,
    ) -> Result<Slot, TableError> {
        if let Some(slot) = self.get(key, strs, budget)? {
            return Ok(slot);
        }
        if key.is_nil() {
            return Err(TableError::NilKey);
        }
        self.new_key(key, strs, budget, stats)
    }

    /// `luaH_setnum` (`ltable.c:500-509`).
    pub(crate) fn set_num(
        &mut self,
        key: i32,
        strs: &Strings,
        budget: &mut Budget,
        stats: &mut TableStats,
    ) -> Result<Slot, TableError> {
        if let Some(slot) = self.get_num(key, budget)? {
            return Ok(slot);
        }
        self.new_key(Value::Number(key.wrapping_shl(12)), strs, budget, stats)
    }

    /// `newkey` (`ltable.c:380-416`): Brent's variation, `firstfree`, rehash when full.
    fn new_key(
        &mut self,
        key: Value,
        strs: &Strings,
        budget: &mut Budget,
        stats: &mut TableStats,
    ) -> Result<Slot, TableError> {
        stats.new_keys += 1;
        let mut mp = self.main_position(key, strs)?;
        let occupied = self.nodes.get(mp).is_some_and(|n| !n.val.is_nil());
        if occupied {
            stats.collisions += 1;
            let mp_key = self.nodes.get(mp).map(|n| n.key).unwrap_or_default();
            let mut othern = self.main_position(mp_key, strs)?;
            let n = self.firstfree;
            if othern != mp {
                // Find the node whose `next` is `mp`.
                let mut steps = 0usize;
                while self.next_of(othern) != Some(mp) {
                    steps += 1;
                    budget.charge(1)?;
                    if steps > self.size() {
                        return Err(TableError::Internal("colliding node is not in its chain"));
                    }
                    othern = self
                        .next_of(othern)
                        .ok_or(TableError::Internal("colliding node is not in its chain"))?;
                }
                let moved = self.nodes.get(mp).copied().unwrap_or_default();
                if let Some(o) = self.nodes.get_mut(othern) {
                    o.next = u32::try_from(n).ok();
                }
                if let Some(slot) = self.nodes.get_mut(n) {
                    *slot = moved;
                }
                if let Some(m) = self.nodes.get_mut(mp) {
                    m.next = None;
                    m.val = Value::Nil;
                }
            } else {
                let mp_next = self.nodes.get(mp).and_then(|m| m.next);
                if let Some(slot) = self.nodes.get_mut(n) {
                    slot.next = mp_next;
                }
                if let Some(m) = self.nodes.get_mut(mp) {
                    m.next = u32::try_from(n).ok();
                }
                mp = n;
            }
        }
        if let Some(m) = self.nodes.get_mut(mp) {
            m.key = key;
        }
        loop {
            let ff_key_nil = self
                .nodes
                .get(self.firstfree)
                .is_none_or(|n| n.key.is_nil());
            if ff_key_nil {
                return Ok(Slot::Node(mp));
            } else if self.firstfree == 0 {
                break;
            } else {
                budget.charge(1)?;
                self.firstfree -= 1;
            }
        }
        // No free node: rehash.
        if let Some(m) = self.nodes.get_mut(mp) {
            m.val = Value::Boolean(false);
        }
        self.rehash(strs, budget, stats)?;
        let slot = self
            .get(key, strs, budget)?
            .ok_or(TableError::Internal("key lost in rehash"))?;
        self.write(slot, Value::Nil);
        Ok(slot)
    }

    /// `rehash` → `numuse` → `computesizes` → `resize` (`ltable.c:181-319`).
    fn rehash(
        &mut self,
        strs: &Strings,
        budget: &mut Budget,
        stats: &mut TableStats,
    ) -> Result<(), TableError> {
        if self.resizing {
            return Err(TableError::Internal("rehash during resize"));
        }
        stats.rehashes += 1;
        // numuse visits every array slot and every node.
        budget.charge(self.array.len().saturating_add(self.nodes.len()))?;
        // numuse (`:202-237`).
        let mut nums = [0usize; MAXBITS as usize + 1];
        let mut totaluse = 0usize;
        let sizearray = self.array.len();
        let mut i = 0usize;
        for lg in 0..=MAXBITS {
            let mut ttlg = twoto(lg);
            if ttlg > sizearray {
                ttlg = sizearray;
                if i >= ttlg {
                    break;
                }
            }
            while i < ttlg {
                if self.array.get(i).is_some_and(|v| !v.is_nil()) {
                    if let Some(c) = nums.get_mut(lg as usize) {
                        *c += 1;
                    }
                    totaluse += 1;
                }
                i += 1;
            }
        }
        let mut narray = totaluse;
        for n in self.nodes.iter().rev() {
            if !n.val.is_nil() {
                if let Some(k) = arrayindex(n.key) {
                    let slice = (log2(k - 1) + 1) as usize;
                    if let Some(c) = nums.get_mut(slice) {
                        *c += 1;
                    }
                    narray += 1;
                }
                totaluse += 1;
            }
        }
        // computesizes (`:181-199`).
        let mut a = nums[0];
        let mut na = a;
        let mut n: i32 = if na == 0 { -1 } else { 0 };
        let mut i = 1u32;
        while a < narray && i <= MAXBITS && narray >= twoto(i - 1) {
            let c = nums.get(i as usize).copied().unwrap_or(0);
            if c > 0 {
                a += c;
                if a >= twoto(i - 1) {
                    n = i as i32;
                    na = a;
                }
            }
            i += 1;
        }
        let nhash = totaluse - na.min(totaluse);
        let nasize = if n < 0 { 0 } else { twoto(n as u32) };
        let lnh = (log2(u32::try_from(nhash).unwrap_or(u32::MAX)) + 1) as u32;
        self.resize(nasize, lnh, strs, budget, stats)
    }

    /// `resize` (`ltable.c:273-312`).
    fn resize(
        &mut self,
        nasize: usize,
        lnh: u32,
        strs: &Strings,
        budget: &mut Budget,
        stats: &mut TableStats,
    ) -> Result<(), TableError> {
        if lnh > MAXBITS {
            return Err(TableError::Overflow(lnh));
        }
        let oldasize = self.array.len();
        // The new vectors are allocated and cleared, the old nodes and the vanishing array slots visited.
        budget.charge(
            nasize
                .saturating_sub(oldasize)
                .saturating_add(twoto(lnh))
                .saturating_add(self.nodes.len())
                .saturating_add(oldasize.saturating_sub(nasize)),
        )?;
        budget.replace(
            self.cells(),
            nasize.max(oldasize).saturating_add(twoto(lnh)),
        )?;
        let old_nodes = std::mem::take(&mut self.nodes);
        if nasize > oldasize {
            self.array.resize(nasize, Value::Nil);
        }
        self.set_node_vector(lnh);
        self.resizing = true;
        let result = (|| {
            if nasize < oldasize {
                let vanishing = self.array.split_off(nasize);
                for (j, v) in vanishing.into_iter().enumerate() {
                    if !v.is_nil() {
                        let k = i32::try_from(nasize + j + 1)
                            .map_err(|_| TableError::Internal("array index overflow"))?;
                        let slot = self.set_num(k, strs, budget, stats)?;
                        self.write(slot, v);
                    }
                }
            }
            for old in old_nodes.iter().rev() {
                if !old.val.is_nil() {
                    let slot = self.set(old.key, strs, budget, stats)?;
                    self.write(slot, old.val);
                }
            }
            Ok(())
        })();
        self.resizing = false;
        result?;
        budget.replace(nasize.max(oldasize) + twoto(lnh), self.cells())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> Budget {
        Budget {
            used: 0,
            max: 1 << 20,
            work: 0,
            max_work: 1 << 24,
        }
    }

    fn num(k: i32) -> Value {
        Value::Number(k << 12)
    }

    #[test]
    fn string_hash_matches_the_formula() {
        // h = 1; h ^= (h<<5) + (h>>2) + 'a' = 1 ^ (32 + 0 + 97) = 1 ^ 129 = 128.
        assert_eq!(string_hash(b"a"), 128);
        assert_eq!(string_hash(b""), 0);
        // Bytes >= 0x80 are unsigned.
        assert_eq!(string_hash(&[0xE9]), 1 ^ (32 + 0xE9));
    }

    #[test]
    fn hashnum_uses_float_bits() {
        // 1.0 fx32 = 4096 raw -> 4097.0f = 0x45800800.
        let bits = 4097.0f32.to_bits();
        assert_eq!(bits, 0x4580_0800);
        assert_eq!(hashnum(4096, 8), (bits % 7) as usize);
        assert_eq!(hashnum(4096, 1), 0);
    }

    #[test]
    fn rehash_sizes_follow_computesizes() {
        let strs = Strings::default();
        let mut stats = TableStats::default();
        let mut b = budget();
        // keys {2} -> array 2.
        let mut t = Table::new(0, 0, &mut b).unwrap();
        let s = t.set_num(2, &strs, &mut b, &mut stats).unwrap();
        t.write(s, Value::Boolean(true));
        assert_eq!(t.array_size(), 2);
        assert_eq!(t.node_count(), 1);
        // keys {1, 5} -> array 1, 5 in the hash.
        let mut t = Table::new(0, 0, &mut b).unwrap();
        for k in [1, 5] {
            let s = t.set_num(k, &strs, &mut b, &mut stats).unwrap();
            t.write(s, Value::Boolean(true));
        }
        assert_eq!(t.array_size(), 1);
        assert_eq!(t.node_count(), 2);
        let keys: Vec<Value> = t.entries().map(|(k, _)| k).collect();
        assert_eq!(keys[0], num(1));
        assert!(keys.contains(&num(5)));
    }

    #[test]
    fn nil_store_takes_a_node() {
        let mut strs = Strings::default();
        let mut stats = TableStats::default();
        let mut b = budget();
        let mut t = Table::new(0, 2, &mut b).unwrap();
        let k = Value::String(strs.intern(b"x"));
        let s = t.set(k, &strs, &mut b, &mut stats).unwrap();
        t.write(s, Value::Nil);
        assert_eq!(stats.new_keys, 1);
        assert!(t.is_empty());
        // Setting it again reuses the dead node in place.
        let s2 = t.set(k, &strs, &mut b, &mut stats).unwrap();
        assert_eq!(s, s2);
        assert_eq!(stats.new_keys, 1);
    }

    #[test]
    fn getnum_quirk_matches_k_shl_24() {
        let strs = Strings::default();
        let mut stats = TableStats::default();
        let mut b = budget();
        // With 2 nodes, `hashnum` takes the bits modulo `(2 - 1) | 1 = 1`: every number has main position 0, so
        // index 1 (raw 4096) and the key raw 1 << 24 share a chain. (With 4 nodes they do not: 4097.0f is
        // 0x45800800 ≡ 1 and 16777216.0f is 0x4B800000 ≡ 2, modulo 3.)
        let lnhash = 1;
        assert_eq!(hashnum(4096, 2), hashnum(1 << 24, 2));
        assert_ne!(hashnum(4096, 4), hashnum(1 << 24, 4));
        let mut t = Table::new(0, lnhash, &mut b).unwrap();
        // Store the key with raw value 1 << 24 (fx32 4096.0) in the hash part.
        let s = t
            .set(Value::Number(1 << 24), &strs, &mut b, &mut stats)
            .unwrap();
        t.write(s, Value::Boolean(true));
        assert_eq!(s, Slot::Node(0));
        // Index 1 hashes as raw 4096; its chain holds 1 << 24, which the quirk (`k << 24`) matches.
        assert_eq!(t.get(num(1), &strs, &mut b).unwrap(), Some(Slot::Node(0)));
        // So `t[1] = x` overwrites the value stored under 1 << 24 and adds no key.
        let s1 = t.set(num(1), &strs, &mut b, &mut stats).unwrap();
        assert_eq!(s1, Slot::Node(0));
        assert_eq!(stats.new_keys, 1);
        // Index 2 (raw 8192; quirk 2 << 24) does not match it.
        assert_eq!(t.get(num(2), &strs, &mut b).unwrap(), None);
    }

    #[test]
    fn work_budget_fails_closed() {
        let mut strs = Strings::default();
        let mut stats = TableStats::default();
        let mut b = budget();
        b.max_work = 100;
        let mut t = Table::new(0, 0, &mut b).unwrap();
        let keys: Vec<Value> = (0..200)
            .map(|i| Value::String(strs.intern(format!("k{i}").as_bytes())))
            .collect();
        let mut err = None;
        for k in keys {
            match t.set(k, &strs, &mut b, &mut stats) {
                Ok(s) => t.write(s, Value::Boolean(true)),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        assert_eq!(err, Some(TableError::Work(100)));
    }
}
