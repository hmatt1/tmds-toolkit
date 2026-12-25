//! [JSON-RPC 2.0](https://www.jsonrpc.org/specification), one message in UTF-8 on each line, in both directions (`docs/studio/scripting.md` 1).
//!
//! One thread reads, one works. The reader keeps lines as they came and only looks at their `id`s: so `calls.cancel` overtakes what waits, however much that is.

use std::collections::VecDeque;
use std::io::{self, BufWriter, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value as Json, json};
use tmds_session::{CallsCancel, Error, Kind, MAX_CALL, Options, read};

use crate::desk::Calls;
use crate::join::Events;
use crate::mcp::Mcp;
use crate::seat::Event;

/// Calls in one batch.
pub const MAX_BATCH: usize = 1000;
/// What the lines that wait, the one that is worked on and the messages that are held back may take in memory, in bytes. With more nothing is read until there is room
/// again: whoever sends without reading answers waits, and no call is ever left out.
const MAX_HELD: usize = 32 << 20;

/// How serving has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Everything that came is done.
    Done,
    /// Nobody reads the answers any more.
    Gone,
    /// A mistake of ours: what is in memory is not to be trusted.
    Broken,
}

/// Makes a panic say where it was and nothing else: its own words could have a name or a path in them.
pub fn quiet_panics() {
    std::panic::set_hook(Box::new(|info| {
        // Only the file's own name: the path is that of the computer it was built on, with somebody's name in it.
        let name = |l: &std::panic::Location<'_>| {
            let file = l.file().rsplit(['/', '\\']).next().unwrap_or_default();
            format!(" ({file}:{})", l.line())
        };
        let at = info.location().map_or(String::new(), name);
        // Whoever has started us may have closed this, too.
        let _ = writeln!(io::stderr(), "The toolkit has made a mistake and ends{at}.");
    }));
}

/// Runs a call, and turns a mistake of ours into its error.
pub fn guarded(run: impl FnOnce() -> Result<Json, Error>) -> (Result<Json, Error>, bool) {
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(r) => {
            let broke = r.as_ref().is_err_and(|e| e.kind == Kind::Internal);
            (r, broke)
        }
        Err(_) => (
            Err(Error::new(
                Kind::Internal,
                "the toolkit has made a mistake; it ends now",
            )),
            true,
        ),
    }
}

// --- lines --------------------------------------------------------------------------------------------------

/// A line as it came.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Text(Vec<u8>),
    /// Longer than a call can be. Nothing of it was kept.
    TooLong,
}

/// Cuts what comes into lines, and never holds more than one call.
pub struct Lines<R> {
    from: R,
    limit: usize,
    held: Vec<u8>,
    /// How much of `held` has been looked through.
    seen: usize,
    skips: bool,
    ended: bool,
}

impl<R: Read> Lines<R> {
    pub fn new(from: R, limit: usize) -> Self {
        Self {
            from,
            limit,
            held: Vec::new(),
            seen: 0,
            skips: false,
            ended: false,
        }
    }
}

impl<R: Read> Iterator for Lines<R> {
    type Item = Line;

    fn next(&mut self) -> Option<Line> {
        loop {
            if let Some(at) = self.held[self.seen..].iter().position(|b| *b == b'\n') {
                let rest = self.held.split_off(self.seen + at + 1);
                let mut line = std::mem::replace(&mut self.held, rest);
                self.seen = 0;
                line.pop();
                if std::mem::take(&mut self.skips) || line.len() > self.limit {
                    return Some(Line::TooLong);
                }
                return Some(Line::Text(line));
            }
            self.seen = self.held.len();
            if self.held.len() > self.limit {
                self.skips = true;
            }
            if self.skips {
                self.held.clear();
                self.seen = 0;
            }
            if self.ended {
                // The last line need not have an end.
                let line = std::mem::take(&mut self.held);
                self.seen = 0;
                return match (std::mem::take(&mut self.skips), line.is_empty()) {
                    (true, _) => Some(Line::TooLong),
                    (false, true) => None,
                    (false, false) => Some(Line::Text(line)),
                };
            }
            let mut piece = [0; 64 << 10];
            match self.from.read(&mut piece) {
                Ok(0) => self.ended = true,
                Ok(n) => self.held.extend_from_slice(&piece[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => self.ended = true,
            }
        }
    }
}

// --- what waits ---------------------------------------------------------------------------------------------

/// The part of a message that the reader looks at.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    id: Option<Json>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default, rename = "params")]
    _params: Option<IgnoredAny>,
}

struct Waiting {
    line: Line,
    /// The `id` of each call on it, and whether it was called off.
    calls: Vec<(Option<Json>, Arc<AtomicBool>)>,
}

impl Waiting {
    fn size(&self) -> usize {
        match &self.line {
            Line::Text(t) => t.len() + 64,
            Line::TooLong => 64,
        }
    }
}

/// About what a message takes once it has been read, in bytes: a list of small things takes many times its text.
fn weight(v: &Json) -> usize {
    const EACH: usize = size_of::<Json>();
    EACH + match v {
        Json::String(s) => s.len(),
        Json::Array(all) => all.iter().map(weight).sum(),
        Json::Object(all) => all
            .iter()
            .map(|(k, v)| 3 * EACH + k.len() + weight(v))
            .sum(),
        _ => 0,
    }
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Waiting>,
    /// See [`MAX_HELD`].
    size: usize,
    /// How much of that is the line that is worked on, with what it has become.
    now_size: usize,
    /// And how much are messages that wait for the end of a batch.
    later_size: usize,
    /// The line that is worked on: its calls, and which of them is next or running.
    now: Vec<(Option<Json>, Arc<AtomicBool>)>,
    at: usize,
    ended: bool,
    /// Nobody works on anything any more.
    is_over: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    more: Condvar,
    /// Something has gone, so that there may be room.
    room: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        // A panic while it is held leaves it sound: only whole things are done with it.
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until so much more fits. One line always does, whatever its size, if nothing else is there. `None`: it is over.
    fn wait_for_room(&self, size: usize) -> Option<MutexGuard<'_, Queue>> {
        let mut q = self.lock();
        while !q.is_over && q.size > 0 && q.size + size > MAX_HELD {
            q = self.room.wait(q).unwrap_or_else(PoisonError::into_inner);
        }
        (!q.is_over).then_some(q)
    }

    /// Whoever waits for room does not wait any more, and nothing is held.
    fn end(&self) {
        let mut q = self.lock();
        q.is_over = true;
        q.waiting = VecDeque::new();
        drop(q);
        self.room.notify_all();
    }

    /// What the line that is worked on takes besides its text.
    fn grows(&self, size: usize) {
        let mut q = self.lock();
        q.size += size;
        q.now_size += size;
    }

    /// The line has been worked on.
    fn is_through(&self) {
        let mut q = self.lock();
        q.size -= std::mem::take(&mut q.now_size);
        drop(q);
        self.room.notify_all();
    }

    /// The same for a message that is held back.
    fn holds(&self, size: usize) {
        let mut q = self.lock();
        q.size += size;
        q.later_size += size;
    }

    /// The messages have gone out.
    fn let_go(&self) {
        let mut q = self.lock();
        q.size -= std::mem::take(&mut q.later_size);
        drop(q);
        self.room.notify_all();
    }

    /// Whoever has sent them is gone.
    fn cancel_all(&self) {
        let mut q = self.lock();
        let gone: usize = q.waiting.drain(..).map(|w| w.size()).sum();
        q.size -= gone;
        for (_, off) in &q.now {
            off.store(true, Ordering::Relaxed);
        }
    }

    /// Asks calls to stop that have not been answered yet. How many.
    fn cancel(&self, id: &Json, whole_batch: bool) -> usize {
        let q = self.lock();
        let at = q.at.min(q.now.len());
        let lines = std::iter::once(&q.now[at..]).chain(q.waiting.iter().map(|w| &w.calls[..]));
        let mut count = 0;
        for calls in lines {
            let is_it = |c: &&(Option<Json>, Arc<AtomicBool>)| c.0.as_ref() == Some(id);
            let found = calls.iter().filter(is_it).count();
            if found == 0 {
                continue;
            }
            for (_, off) in calls.iter().filter(|c| whole_batch || is_it(c)) {
                count += usize::from(!off.swap(true, Ordering::Relaxed));
            }
        }
        count
    }
}

// --- out ----------------------------------------------------------------------------------------------------

/// Whoever writes answers. Only whole lines go out: what comes while a batch is being answered waits for the end of that line.
struct Out<W: Write> {
    to: BufWriter<W>,
    in_batch: bool,
    /// Whether the batch has an answer already.
    any: bool,
    later: Vec<Json>,
    gone: bool,
}

impl<W: Write> Out<W> {
    fn put(&mut self, bytes: &[u8]) {
        self.gone |= self.to.write_all(bytes).is_err();
    }

    fn json(&mut self, message: &Json) {
        self.gone |= serde_json::to_writer(&mut self.to, message).is_err();
    }

    fn line(&mut self, message: &Json) {
        self.json(message);
        self.put(b"\n");
        self.gone |= self.to.flush().is_err();
    }

    /// An answer of the call that is worked on.
    fn answer(&mut self, message: &Json) {
        if !self.in_batch {
            return self.line(message);
        }
        self.put(if self.any { b"," } else { b"[" });
        self.any = true;
        self.json(message);
    }

    /// Something that belongs to no call of the batch.
    fn beside(&mut self, message: Json, shared: &Shared) {
        if self.in_batch {
            shared.holds(weight(&message));
            self.later.push(message);
        } else {
            self.line(&message);
        }
    }

    fn event(&mut self, e: Event, shared: &Shared) {
        let message = json!({ "jsonrpc": "2.0", "method": e.method, "params": e.params });
        self.beside(message, shared);
    }

    fn begin_batch(&mut self) {
        (self.in_batch, self.any) = (true, false);
    }

    fn end_batch(&mut self, shared: &Shared) {
        if self.any {
            self.put(b"]\n");
            self.gone |= self.to.flush().is_err();
        }
        self.in_batch = false;
        for m in std::mem::take(&mut self.later) {
            self.line(&m);
        }
        shared.let_go();
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn error_message(id: Json, error: &Json) -> Json {
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

/// The standard's own errors, for what is no call.
fn no_call(code: i32, text: &str) -> Json {
    json!({ "code": code, "message": text, "data": { "kind": "invalid" } })
}

pub fn as_json(e: &Error) -> Json {
    serde_json::to_value(e).unwrap_or_default()
}

// --- messages -----------------------------------------------------------------------------------------------

/// A call, as a line of JSON-RPC or of a script has it.
#[derive(Debug)]
pub struct Message {
    /// `None`: nobody waits for an answer.
    pub id: Option<Json>,
    pub method: String,
    pub params: Json,
    pub options: Options,
}

impl Message {
    /// Reads one. `strict`: as the standard has it, with `jsonrpc`. In a script nobody has to write that.
    ///
    /// # Errors
    /// What is wrong, as an error message, with the `id` as far as it is known.
    pub fn read(m: Json, strict: bool) -> Result<Self, (Json, Json)> {
        let Json::Object(mut m) = m else {
            return Err((Json::Null, no_call(-32600, "a call is an object")));
        };
        let id = m.remove("id");
        let bad = |id: &Option<Json>, text: &str| {
            Err((id.clone().unwrap_or_default(), no_call(-32600, text)))
        };
        if id
            .as_ref()
            .is_some_and(|i| !(i.is_string() || i.is_number() || i.is_null()))
        {
            return bad(&None, "an id is a text or a number");
        }
        let version = m.remove("jsonrpc");
        if version.as_ref().map_or(strict, |v| v != "2.0") {
            return bad(&id, "jsonrpc has to be \"2.0\"");
        }
        let Some(Json::String(method)) = m.remove("method") else {
            return bad(&id, "a call has a method, like \"ghosts.list\"");
        };
        let params = m.remove("params").unwrap_or_default();
        let options = m.remove("options");
        if !m.is_empty() {
            return bad(
                &id,
                "a call has jsonrpc, id, method, params and options, and nothing else",
            );
        }
        let options = options.map_or(Ok(Options::default()), Options::read);
        match options {
            Ok(options) => Ok(Self {
                id,
                method,
                params,
                options,
            }),
            Err(e) => Err((id.unwrap_or_default(), as_json(&e))),
        }
    }
}

// --- serving ------------------------------------------------------------------------------------------------

/// Cuts a mark off that some programs put before the first line, and what is only space.
fn trimmed(line: &[u8]) -> &[u8] {
    line.strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(line)
        .trim_ascii()
}

/// Whose lines they are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Our own.
    Rpc,
    /// The Model Context Protocol: it calls off with a notification, and what was called off is not answered at all.
    Mcp,
}

/// Reads until nothing more comes. `is_guest`: then nobody is there any more, and nobody waits for anything.
fn read_lines<W: Write>(
    input: impl Read,
    (way, is_guest): (Way, bool),
    shared: &Shared,
    out: &Mutex<Out<W>>,
) {
    for line in Lines::new(input, MAX_CALL) {
        let mut calls = Vec::new();
        if let Line::Text(text) = &line {
            let text = trimmed(text);
            if text.is_empty() {
                continue;
            }
            // What is wrong with a line is said when its turn comes.
            if text[0] == b'[' {
                let heads: Vec<Head> = serde_json::from_slice(text).unwrap_or_default();
                calls.extend(heads.into_iter().take(MAX_BATCH + 1).map(|h| h.id));
            } else if let Ok(h) = serde_json::from_slice::<Head>(text) {
                let is_done = match (way, h.method.as_deref()) {
                    (Way::Rpc, Some("calls.cancel")) => cancel_now(text, shared, out),
                    (Way::Mcp, Some("notifications/cancelled")) => {
                        let m: Json = serde_json::from_slice(text).unwrap_or_default();
                        shared.cancel(&m["params"]["requestId"], false);
                        true
                    }
                    _ => false,
                };
                if is_done {
                    continue;
                }
                calls.push(h.id);
            }
        }
        let calls: Vec<_> = calls.into_iter().map(|id| (id, Arc::default())).collect();
        let w = Waiting { line, calls };
        let size = w.size();
        let Some(mut q) = shared.wait_for_room(size) else {
            return;
        };
        q.size += size;
        q.waiting.push_back(w);
        drop(q);
        shared.more.notify_one();
    }
    if is_guest {
        shared.cancel_all();
    }
    shared.lock().ended = true;
    shared.more.notify_one();
}

/// Does a `calls.cancel` at once. `false`: something is wrong with it, which is said when its turn comes.
fn cancel_now<W: Write>(text: &[u8], shared: &Shared, out: &Mutex<Out<W>>) -> bool {
    let message = serde_json::from_slice(text)
        .ok()
        .and_then(|m| Message::read(m, true).ok());
    let Some(m) = message else { return false };
    let Ok(CallsCancel { id, batch }) = read(m.params) else {
        return false;
    };
    let count = shared.cancel(&id.0, batch);
    if let Some(id) = m.id {
        let result = json!({ "jsonrpc": "2.0", "id": id, "result": { "asked_to_stop": count } });
        lock(out).beside(result, shared);
        // Whoever only calls off, on and on, waits as well.
        drop(shared.wait_for_room(0));
    }
    true
}

/// Answers calls until the input ends.
pub fn serve(
    desk: &mut dyn Calls,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
) -> End {
    each_line(Way::Rpc, None, input, output, |line, shared, out| {
        one_line(desk, line, shared, out)
    })
}

/// The same in a studio where others do something, too: that is told as it happens, and not only after a call.
pub fn serve_beside(
    desk: &mut dyn Calls,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
    events: &Arc<Events>,
) -> End {
    others(desk, input, output, events, false)
}

/// The app's side of that. When the input ends, whoever has sent the calls is gone, so what has not begun does not begin, and nobody waits for a job.
pub fn serve_guest(
    desk: &mut dyn Calls,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
    events: &Arc<Events>,
) -> End {
    others(desk, input, output, events, true)
}

fn others(
    desk: &mut dyn Calls,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
    events: &Arc<Events>,
    is_guest: bool,
) -> End {
    let more = Some((Arc::clone(events), is_guest));
    let end = each_line(Way::Rpc, more, input, output, |line, shared, out| {
        one_line(desk, line, shared, out)
    });
    events.close();
    end
}

/// Answers an assistant until the input ends. A mistake of ours is the end of one studio, not of the others.
pub fn serve_mcp(
    mcp: &mut Mcp,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
) -> End {
    each_line(Way::Mcp, None, input, output, |line, shared, out| {
        let read = match &line {
            Line::Text(t) => serde_json::from_slice(trimmed(t)).ok(),
            Line::TooLong => None,
        };
        let Some(message) = read else {
            let text = "a line is one message, JSON in UTF-8, and not longer than 5 MB";
            lock(out).line(&error_message(Json::Null, &no_call(-32700, text)));
            return None;
        };
        shared.grows(weight(&message));
        let now = shared.lock().now.first().map(|(_, off)| Arc::clone(off));
        let off = now.unwrap_or_default();
        let cancelled = || off.load(Ordering::Relaxed);
        let answer = if cancelled() {
            None
        } else {
            mcp.message(message, &cancelled)
        };
        shared.lock().at = 1;
        if let Some(a) = answer.filter(|_| !cancelled()) {
            lock(out).line(&a);
        }
        None
    })
}

/// However serving ends, the thread that reads ends with it: it may be waiting for room that nobody makes any more, with all that is held.
struct EndsReading(Arc<Shared>);

impl Drop for EndsReading {
    fn drop(&mut self) {
        self.0.end();
    }
}

fn each_line<W: Write + Send + 'static>(
    way: Way,
    others: Option<(Arc<Events>, bool)>,
    input: impl Read + Send + 'static,
    output: W,
    mut run: impl FnMut(Line, &Shared, &Mutex<Out<W>>) -> Option<End>,
) -> End {
    let is_guest = others.as_ref().is_some_and(|o| o.1);
    let shared = Arc::new(Shared::default());
    let _ends = EndsReading(Arc::clone(&shared));
    let out = Out {
        to: BufWriter::new(output),
        in_batch: false,
        any: false,
        later: Vec::new(),
        gone: false,
    };
    let out = Arc::new(Mutex::new(out));
    {
        let (shared, out) = (Arc::clone(&shared), Arc::clone(&out));
        // It may wait for a line when all else has ended, and goes with the program then.
        let reader = std::thread::Builder::new().name("lines".into());
        if reader
            .spawn(move || read_lines(input, (way, is_guest), &shared, &out))
            .is_err()
        {
            return End::Broken;
        }
    }
    if let Some((events, _)) = others {
        let (shared, out) = (Arc::clone(&shared), Arc::clone(&out));
        let tell = move || {
            while let Some(all) = events.wait() {
                let mut out = lock(&out);
                all.into_iter().for_each(|e| out.event(e, &shared));
                if out.gone {
                    break;
                }
            }
        };
        let teller = std::thread::Builder::new().name("events".into());
        if teller.spawn(tell).is_err() {
            return End::Broken;
        }
    }
    loop {
        let line = {
            let mut q = shared.lock();
            loop {
                if let Some(w) = q.waiting.pop_front() {
                    q.now_size = w.size();
                    (q.now, q.at) = (w.calls, 0);
                    break w.line;
                }
                if q.ended {
                    return End::Done;
                }
                q = shared.more.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let end = run(line, &shared, &out);
        shared.is_through();
        if lock(&out).gone {
            return End::Gone;
        }
        if let Some(end) = end {
            return end;
        }
    }
}

fn one_line<W: Write>(
    desk: &mut dyn Calls,
    line: Line,
    shared: &Shared,
    out: &Mutex<Out<W>>,
) -> Option<End> {
    let refuse = |error: &Json| lock(out).line(&error_message(Json::Null, error));
    let text = match &line {
        Line::Text(t) => trimmed(t),
        Line::TooLong => {
            refuse(&as_json(&Error::too_large("bytes in a line", MAX_CALL)));
            return None;
        }
    };
    let message: Json = match serde_json::from_slice(text) {
        Ok(m) => m,
        Err(_) => {
            refuse(&no_call(-32700, "this line is no JSON in UTF-8"));
            return None;
        }
    };
    drop(line);
    shared.grows(weight(&message));
    let Json::Array(batch) = message else {
        return one_call(desk, message, shared, out, 0).then_some(End::Broken);
    };
    if batch.is_empty() || batch.len() > MAX_BATCH {
        refuse(&no_call(-32600, "a batch has 1 to 1000 calls"));
        return None;
    }
    lock(out).begin_batch();
    let mut broke = false;
    for (i, message) in batch.into_iter().enumerate() {
        broke = one_call(desk, message, shared, out, i);
        if broke || lock(out).gone {
            break;
        }
    }
    // Also after a mistake of ours: what was answered can be read.
    lock(out).end_batch(shared);
    broke.then_some(End::Broken)
}

/// Runs one call and writes its answer. Whether something of ours broke.
fn one_call<W: Write>(
    desk: &mut dyn Calls,
    message: Json,
    shared: &Shared,
    out: &Mutex<Out<W>>,
    at: usize,
) -> bool {
    let off = {
        let mut q = shared.lock();
        q.at = at;
        q.now
            .get(at)
            .map(|(_, off)| Arc::clone(off))
            .unwrap_or_default()
    };
    let m = match Message::read(message, true) {
        Ok(m) => m,
        Err((id, error)) => {
            lock(out).answer(&error_message(id, &error));
            return false;
        }
    };
    let cancelled = || off.load(Ordering::Relaxed);
    let (result, broke) = if cancelled() {
        (
            Err(Error::new(Kind::Cancelled, "this call was called off")),
            false,
        )
    } else if let ("calls.cancel", Ok(CallsCancel { id, batch })) =
        (m.method.as_str(), read(m.params.clone()))
    {
        // In a batch it has its turn like all others.
        (
            Ok(json!({ "asked_to_stop": shared.cancel(&id.0, batch) })),
            false,
        )
    } else {
        guarded(|| desk.call(&m.method, m.params, &m.options, &cancelled))
    };
    // From here on nobody can stop it any more.
    shared.lock().at = at + 1;
    let events = if broke {
        Vec::new()
    } else {
        desk.take_events()
    };
    let mut out = lock(out);
    if let Some(id) = m.id {
        out.answer(&match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => error_message(id, &as_json(&e)),
        });
    }
    events.into_iter().for_each(|e| out.event(e, shared));
    drop(out);
    desk.is_answered();
    broke
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// What counts is memory, not the length of a text, and all of it is given back.
    #[test]
    fn what_calls_become_and_what_is_held_back_counts() {
        let shared = Shared::default();
        // Two bytes each as text.
        let text = 2 * 2_000_000;
        let call = json!({ "params": vec![0; 2_000_000] });
        assert!(weight(&call) > 8 * text && weight(&call) > MAX_HELD);
        shared.grows(weight(&call));
        std::thread::scope(|threads| {
            let (to, from) = std::sync::mpsc::channel();
            let shared = &shared;
            threads.spawn(move || {
                drop(shared.wait_for_room(1));
                to.send(()).expect("sends");
            });
            let short = std::time::Duration::from_millis(100);
            assert!(from.recv_timeout(short).is_err(), "nothing more is read");
            shared.is_through();
            from.recv().expect("now it is");
        });
        let mut out = Out {
            to: io::BufWriter::new(Vec::new()),
            in_batch: false,
            any: false,
            later: Vec::new(),
            gone: false,
        };
        out.begin_batch();
        out.beside(json!("x".repeat(1000)), &shared);
        assert!(shared.lock().size > 1000 && out.to.get_ref().is_empty());
        out.end_batch(&shared);
        let left = shared.lock();
        assert_eq!((left.size, left.later_size), (0, 0));
        assert!(out.to.get_ref().len() > 1000);
    }

    /// Somebody sends more than there is room for, reads nothing and goes. The thread that reads for them ends too, with everything it holds.
    #[test]
    fn a_reader_ends_with_its_connection() {
        /// The same line without end. When it is dropped nobody reads any more.
        struct Much {
            line: Vec<u8>,
            at: usize,
            read: Arc<AtomicUsize>,
            gone: std::sync::mpsc::Sender<()>,
        }
        impl Read for Much {
            fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
                let n = to.len().min(self.line.len() - self.at);
                to[..n].copy_from_slice(&self.line[self.at..][..n]);
                self.at = (self.at + n) % self.line.len();
                self.read.fetch_add(n, Ordering::Relaxed);
                Ok(n)
            }
        }
        impl Drop for Much {
            fn drop(&mut self) {
                let _ = self.gone.send(());
            }
        }
        /// Nobody reads the answers.
        struct Gone;
        impl Write for Gone {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }
        /// Answers when nothing more is read.
        struct Slow(Arc<AtomicUsize>);
        impl Calls for Slow {
            fn call(
                &mut self,
                _: &str,
                _: Json,
                _: &Options,
                _: &dyn Fn() -> bool,
            ) -> Result<Json, Error> {
                let mut before = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    let now = self.0.load(Ordering::Relaxed);
                    if now == before && now > MAX_HELD / 2 {
                        return Ok(Json::Null);
                    }
                    before = now;
                }
            }
            fn take_events(&mut self) -> Vec<Event> {
                Vec::new()
            }
        }
        let read = Arc::new(AtomicUsize::new(0));
        let (gone, ends) = std::sync::mpsc::channel();
        let line =
            json!({ "jsonrpc": "2.0", "id": 1, "method": "a", "params": "x".repeat(1 << 20) });
        let input = Much {
            line: (line.to_string()
                + "
")
            .into_bytes(),
            at: 0,
            read: Arc::clone(&read),
            gone,
        };
        let end = serve_guest(&mut Slow(read), input, Gone, &Arc::default());
        assert_eq!(end, End::Gone);
        let patience = std::time::Duration::from_secs(20);
        ends.recv_timeout(patience).expect("the thread has ended");
    }
}
