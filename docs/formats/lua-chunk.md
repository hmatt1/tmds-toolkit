# Lua chunks: `.dcsc`, `.luac`

Status: spec for M1, written 2026-12-21 from the decompilation; review-gate fixes applied 2026-12-21 (§2.6,
§2.8, §3.2, §5.1-5.5, §6.3). Implemented by `tmds_core::lua`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are
the anchor; line numbers are as of 2026-12-21. The game's Lua is `src/vendor/lua/` (Lua 5.0.2 with the game's
changes, each marked `TM` in the source and listed in `src/vendor/lua/TM_CHANGES.diff`); paths below without a
directory are in `src/vendor/lua/src/`. Statements marked **(ROM)** are not in the code: they are observed on the
supported ROM's 163 chunks (SHA-1 `cb3d7bc7…1ade`). Statements marked **(model)** first came from a scratch model of
the game's `ltable.c` run over those chunks (§4.3). **They are now confirmed by the game's own code**: the
decompilation's Lua, built for the host (`docs/oracle.md`), runs all 163 chunks, and its canonical dump (§9) equals
tmds-core's byte for byte, including the `lua_next` order of every table
(`crates/tmds-oracle/tests/lua_core_vs_game.rs`). Everything else is read from the code.

## 1. How the game loads a chunk

- **File lookup.** `ScriptFile::load` (`src/resources/script_file.cpp:60-99`) tries, in this order,
  `scripts/<name>.lua`, `scripts/<name>.luac`, `scenes/<name>.dcs`, `scenes/<name>.dcsc` and opens the first that
  exists (`:62-76`). It reads the whole file into a buffer one byte larger than the file. If the first four bytes
  are not the Lua signature `1B 4C 75 61` (ESC `Lua`) it appends a NUL and counts it in the size (`:85-89`); a
  compiled chunk is passed with its exact size. **(ROM)** The VFS holds no `.lua` or `.dcs` file: all 163 scripts
  are compiled chunks (135 `Scenes/**/*.dcsc`, 28 `Scripts/**/*.luac`).
- **State.** `LuaScript::LuaScript` (`src/lua/lua_script.cpp:42-51`) creates a state with `lua_open` and opens
  only the `base`, `table` and (fixed-point) `math` libraries. It registers **no game functions**. The panic
  function does nothing (`onLuaPanic`, `:103-105`).
- **Run.** `ScriptLoader::load` (`src/lua/script_loader.cpp:21-34`) runs each script in a **new** `LuaScript`, then
  forces a garbage collection. `LuaScript::run` (`src/lua/lua_script.cpp:73-85`) calls `luaL_loadbuffer` and then
  `lua_pcall(L, 0, 0, 0)` (no arguments, results dropped); an error is popped and reported only as failure.
- **Binary or text.** `luaL_loadbuffer` (`lib/lauxlib.c:507-513`) hands the whole buffer to `lua_load` in one
  piece (reader `getS`, `:497-504`). `lua_load` (`lapi.c:725-737`) looks at the first byte: if it is ESC
  (`LUA_SIGNATURE[0]`) the chunk is undumped (`f_parser`, `ldo.c:453-464` → `luaU_undump`); otherwise the
  parser is called, and the game's parser is a stub that raises `"parser not loaded"` (TM change in `ldo.c`). So
  **the game runs compiled chunks only**.
- **Read back.** C++ reads the results only through the globals: `LuaScript::getGlobal`
  (`src/lua/lua_script.cpp:87-93`) and the `LuaRef` helpers (`src/lua/lua_ref.cpp`, §6.2).

## 2. Chunk format (`lundump.c`)

### 2.1 Primitive reads

`LoadState` reads from a ZIO stream. Every multi-byte value is read with `LoadBlock` (`lundump.c:47-57`): with
`swap` clear it is a plain copy of `size` bytes, i.e. **native order, little-endian on the DS**. Running out of
input anywhere raises `"unexpected end of file"` (`ezgetc` `:34-39`, `ezread` `:41-45`; `luaZ_read` returns the
number of missing bytes, `lzio.c:50-69`).

| Read | Bytes | Rule | Code |
|---|---|---|---|
| `LoadByte` | 1 | unsigned | `lundump.c:19` |
| `LoadInt` | 4 (`sizeof(int)`) | signed; **negative → error** `"bad integer"` | `LoadInt` `:76-82` |
| `LoadSize` | 4 (`sizeof(size_t)` on ARM) | unsigned, no check | `LoadSize` `:84-89` |
| `LoadNumber` | 4 (`sizeof(lua_Number)`) | signed `int` = fx32 raw value | `LoadNumber` `:91-96`; `lua_Number` is `int` (`src/vendor/lua/tm_prefix.h:9`) |
| `LoadVector` | `m × size` | `m` items of `size` bytes, native order | `LoadVector` `:59-74` |

**4-byte `size_t`.** `LoadSize` reads `sizeof(size_t)` bytes, and the header (§2.2) requires that byte count to
be 4. A reader on a 64-bit host must read a little-endian `u32` here, not the host's `size_t` (stock Lua built
for a 64-bit host rejects these chunks at the header check).

### 2.2 Header (`LoadHeader`, `lundump.c:226-252`)

| Offset | Size | Value **(ROM: all 163 identical)** | Rule |
|---|---|---|---|
| 0 | 4 | `1B 4C 75 61` | `LoadSignature` `:207-213`: compared byte by byte with `LUA_SIGNATURE` (`lundump.h:26`); mismatch → `"bad signature"` |
| 4 | 1 | `0x50` | version: must be `<= VERSION` and `>= VERSION0`, both `0x50` (`lundump.h:27-28`), so exactly `0x50` (`:231-239`) |
| 5 | 1 | `0x01` | endianness: `swap = (luaU_endianness() != byte)` (`:240`); `luaU_endianness` is 1 on the little-endian DS (`:282-286`). **Any value other than 1 makes the game byte-swap**, not only 0 |
| 6 | 1 | `0x04` | `sizeof(int)` (`TestSize`, `:215-221,241`) |
| 7 | 1 | `0x04` | `sizeof(size_t)` (`:242`) |
| 8 | 1 | `0x04` | `sizeof(Instruction)` (`:243`); `Instruction` is `unsigned long`, 32 bits (`llimits.h:117`) |
| 9 | 1 | `0x06` | `SIZE_OP` (`:244`, `lopcodes.h:42`) |
| 10 | 1 | `0x08` | `SIZE_A` (`:245`, `lopcodes.h:40`) |
| 11 | 1 | `0x09` | `SIZE_B` (`:246`, `lopcodes.h:38`) |
| 12 | 1 | `0x09` | `SIZE_C` (`:247`, `lopcodes.h:37`) |
| 13 | 1 | `0x04` | `sizeof(lua_Number)` (`:248`) |
| 14 | 4 | `76 5E DF 01` = 31 415 926 | test number, `LoadNumber` (`:249`) |

**Test number.** `TEST_NUMBER` is `(lua_Number)3.14159265358979323846E7` (`lundump.h:32`). With `lua_Number` =
`int` the cast truncates to **31 415 926 = `0x01DF5E76`**, and the check `(long)x != (long)tx` (`:250`) compares
two ints, so the 4 bytes must be exactly that value; "errors in the last bits" are not tolerated. Note that this is
the plain integer, **not** an fx32 encoding of π·10⁷.

The header is 18 bytes. `luaU_undump` then reads one function, the main chunk (`LoadChunk`, `:254-258`, with
parent source NULL).

### 2.3 Function prototype (`LoadFunction`, `lundump.c:187-205`)

In this order, no padding or alignment:

| # | Field | Read | Rule |
|---|---|---|---|
| 1 | `source` | string (§2.4) | NULL (size 0) → inherits the parent's source (`:190`); the main chunk's parent is NULL |
| 2 | `lineDefined` | `LoadInt` | |
| 3 | `nups` | `LoadByte` | number of upvalues |
| 4 | `numparams` | `LoadByte` | |
| 5 | `is_vararg` | `LoadByte` | |
| 6 | `maxstacksize` | `LoadByte` | must be ≤ `MAXSTACK` = 250 (`precheck`, `ldebug.c:276`; `llimits.h:143`) |
| 7 | line info | `LoadInt n`, then `n` × `int` (`LoadLines`, `:133-139`) | `n` must be 0 or equal to the code size (`precheck`, `ldebug.c:277`) |
| 8 | local variables | `LoadInt n`, then `n` × {string `varname`, `LoadInt startpc`, `LoadInt endpc`} (`LoadLocals`, `:119-131`) | |
| 9 | upvalue names | `LoadInt n`, then `n` × string (`LoadUpvalues`, `:141-151`) | `n` must be 0 or `nups`, else `"bad nupvalues"` |
| 10 | constants | `LoadInt n`, then `n` × {`LoadByte` type tag, payload} (`LoadConstants`, `:155-180`) | tags below |
| 11 | nested prototypes | `LoadInt n`, then `n` × `LoadFunction(S, this.source)` (`:181-184`) | read **inside** `LoadConstants`, before the code |
| 12 | code | `LoadInt n`, then `n` × `Instruction` (u32) (`LoadCode`, `:111-117`) | |

Then `luaG_checkcode` (§2.6) runs on the function (`:201-203`); `TRUST_BINARIES`, which would skip it, is not
defined anywhere in the decompilation.

Constant type tags (`src/vendor/lua/include/lua.h:62-66`):

| Tag | Type | Payload |
|---|---|---|
| 0 | nil | none |
| 3 | number | `LoadNumber`: 4-byte fx32 raw value |
| 4 | string | string (§2.4) |
| other (incl. 1 boolean) | — | error `"bad constant type"` (`:176-178`) |

### 2.4 Strings (`LoadString`, `lundump.c:98-109`)

- `LoadSize` gives `size`, the byte count **including** a trailing NUL. `size == 0` means a NULL string (no
  bytes follow).
- Otherwise `size` bytes are read, and the string is the first `size - 1` of them (`luaS_newlstr(..., size-1)`,
  `:107`). **The game does not check that the last byte is NUL**; it is simply dropped. Inner NUL bytes are kept
  (Lua strings are counted).
- A NULL string is fine for `source` (inherits, §2.3) but for a string **constant** the game would store a string
  object pointer of NULL and crash later. A decoder rejects it.
- The writer side (`DumpString`, `ldump.c:55-65`) writes `len + 1` and the bytes with their NUL, or size 0 for
  NULL.

### 2.5 End of chunk

`luaU_undump` returns after the main function; nothing checks for bytes after it, and `getS` delivers the whole
buffer, so trailing bytes are ignored by the game. **(ROM)** No chunk has trailing bytes: every byte of all 163
files belongs to the header or the main function.

### 2.6 Code check (`luaG_checkcode`, `ldebug.c:438-440` → `luaG_symbexec` `:304-429`)

A failed check raises `"bad code"`. The rules a decoder must reproduce (or be stricter than):

- `precheck` (`:275-281`): `maxstacksize ≤ 250`; line info size 0 or = code size; the **last instruction is
  `RETURN`** (so the code is never empty in a valid chunk; with size 0 the game would read before the array).
- **Opcode range.** `GET_OPCODE` yields 6 bits (0..63), and `luaG_symbexec` indexes `luaP_opmodes[op]`
  (`getOpMode`/`testOpMode`, `:316-342`), an array of `NUM_OPCODES` = 35 entries (`lopcodes.c:64`), **without a
  range check**. An opcode ≥ 35 reads past the table in the game; a decoder must require `op < 35` explicitly.
- For every instruction (`:309-427`): `A < maxstacksize` (`checkreg`, `:271,315`). By the opcode's mode
  (`luaP_opmodes`, `lopcodes.c:64-101`): a register B (`OpModeBreg`) must be `< maxstacksize`; an RK operand
  (`OpModeBrk`/`OpModeCrk`) must be a register `< maxstacksize` or a constant index `< sizek` (`checkRK`,
  `:299-301`); an iABx operand flagged `OpModeK` must be `< sizek`.
- Tests (`OpModeT`: EQ, LT, LE, TEST, TFORLOOP) must be followed by a `JMP` and not be among the last two
  instructions (`:342-345`).
- Per opcode (`:346-426`), with `B`, `C` the instruction's unsigned fields (`b`, `c` in the code):
  - LOADBOOL: C = 0, or not among the last two (`pc+2 < sizecode`, `:347-350`).
  - GETUPVAL/SETUPVAL: `B < nups` (`:356-360`).
  - GETGLOBAL/SETGLOBAL: `K(Bx)` is a **string** constant (`:361-365`; `Bx < sizek` is already checked by mode).
  - SELF: `A+1 < maxstacksize` (`:366-370`).
  - CONCAT: B is a register by mode (`B < maxstacksize`), plus `C < 250` (`MAXSTACK`, not `maxstacksize`) and
    `B < C` (`:371-375`). Since `B < C`, `C` itself is not checked against `maxstacksize`; the game reads
    registers up to `C` at run time. A decoder should require `B < C < maxstacksize` (stricter).
  - TFORLOOP: `A+C+5 < maxstacksize`, then falls through to FORLOOP's check (`:376-379`).
  - FORLOOP (and TFORLOOP): `A+2 < maxstacksize` (`:380-382`), then falls through to JMP's check.
  - JMP (and both for-loops): `dest = pc + 1 + b` must satisfy `0 ≤ dest < sizecode` (`:383-390`). For JMP and
    FORLOOP (iAsBx), `b` is `sBx`; for **TFORLOOP** (iABC) `b` is the **unsigned B field**, not a jump offset (its
    real jump is the following JMP). TFORPREP (iAsBx) has no jump check.
  - CALL/TAILCALL (`:391-404`): if `B ≠ 0`, `A+B-1 < maxstacksize`; if `C = 0` (open results) the next
    instruction must be CALL/TAILCALL/RETURN with B = 0, or SETLISTO (`checkopenop`, `:284-296`); if `C ≥ 2`,
    `A+C-2 < maxstacksize`; `C = 1` (no results) has no check.
  - RETURN (`:405-409`): only when `B > 1`, `A+B-2 < maxstacksize`; B = 0 (open) and B = 1 (no results) have no
    check. **(ROM)** Every chunk ends `RETURN 0 1`.
  - SETLIST: `A + (Bx & 31) + 1 < maxstacksize` (`:410-413`). SETLISTO has no check.
  - CLOSURE: `Bx < sizep`, `pc + nups(child) < sizecode`, and the `nups(child)` following instructions are MOVE or
    GETUPVAL (`:414-424`).

### 2.7 Writer (`ldump.c`, for byte-exact re-encoding)

`ldump.c` is in the decompilation's source tree but **not in the ROM** (`docs/2026-11-22_lua_game_changes.md`
table, "Not in the ROM"). It is the exact inverse of §2.2-2.4: `DumpHeader` (`ldump.c:142-156`) writes the same
14 bytes and `TEST_NUMBER`; `DumpFunction` (`:127-140`) writes the fields of §2.3 in the same order, and writes
`source` as NULL when it equals the parent's (`:129`). So re-encoding a nested function byte-exactly needs the
model to keep whether its source was present, not just its value. **(ROM)** Every chunk is a single function, so
this does not arise in the corpus.

### 2.8 Decoder rules (stricter than the game)

Accept only: the exact 18-byte header of §2.2 (endianness byte 1, no swap); every count non-negative and
bounded by the bytes left before allocating; constant tags 0/3/4; string constants non-NULL and ending in NUL;
`source` NULL or ending in NUL; upvalue-name count 0 or `nups`; §2.6's checks, with `op < 35` required explicitly
and CONCAT's `C < maxstacksize`; no trailing bytes.

Debug strings: `locvars[i].varname` is read with `LoadString` (`lundump.c:127`) and can therefore be NULL, but
`luaF_getlocalname` returns `getstr(varname)` (`lfunc.c:128-130`), which dereferences it; `upvalues[i]` is read
the same way (`lundump.c:150`). A decoder requires both non-NULL and ending in NUL, like string constants.

## 3. Instruction encoding (`lopcodes.h`, `lopcodes.c`)

### 3.1 Fields

A 32-bit instruction, bit 0 = least significant (`lopcodes.h:37-47`, getters `:79-98`):

| Field | Bits | Width | Range |
|---|---|---|---|
| OP | 0-5 | 6 | 0..34 used (`NUM_OPCODES` = 35, `:189`) |
| C | 6-14 | 9 | 0..511 |
| B | 15-23 | 9 | 0..511 |
| Bx | 6-23 | 18 | 0..262 143 (`MAXARG_Bx`, `:56`) |
| sBx | 6-23 | 18 | `Bx - 131 071` (`MAXARG_sBx` = 131 071, `:57,98`) |
| A | 24-31 | 8 | 0..255 (`GETARG_A` is a plain shift, `:82`) |

Limits: `MAXARG_A` 255, `MAXARG_B`/`MAXARG_C` 511 (`:64-66`); `NO_REG` = 255 (`:117`); `MAXSTACK` = 250
registers (`llimits.h:143`); `LFIELDS_PER_FLUSH` = 32 (`lopcodes.h:235`).

**RK operands.** A B or C operand `x` marked RK means register `x` if `x < 250`, else constant `x − 250`
(`RKB`/`RKC`, `lvm.c:392,394`). So only constants 0..261 are reachable through RK; LOADK, GETGLOBAL, SETGLOBAL
reach any constant through Bx.

### 3.2 Opcodes

Mode and operand kinds from `luaP_opmodes` (`lopcodes.c:64-101`; masks `lopcodes.h:210-218`); meaning from
`lopcodes.h:131-186` and `luaV_execute` (`lvm.c:401-783`). R = register, K = constant, RK = §3.1.

| # | Name | Mode | Operands | Meaning |
|---|---|---|---|---|
| 0 | MOVE | ABC | A, B reg | R(A) := R(B) |
| 1 | LOADK | ABx | Bx K | R(A) := K(Bx) |
| 2 | LOADBOOL | ABC | B value, C flag | R(A) := boolean B; if C, skip next |
| 3 | LOADNIL | ABC | B reg | R(A..B) := nil |
| 4 | GETUPVAL | ABC | B upvalue | R(A) := upvalue B |
| 5 | GETGLOBAL | ABx | Bx K (string) | R(A) := globals[K(Bx)] |
| 6 | GETTABLE | ABC | B reg, C RK | R(A) := R(B)[RK(C)] |
| 7 | SETGLOBAL | ABx | Bx K (string) | globals[K(Bx)] := R(A) |
| 8 | SETUPVAL | ABC | B upvalue | upvalue B := R(A) |
| 9 | SETTABLE | ABC | B RK, C RK | R(A)[RK(B)] := RK(C) |
| 10 | NEWTABLE | ABC | B array size (float byte), C log2 hash size | R(A) := new table |
| 11 | SELF | ABC | B reg, C RK | R(A+1) := R(B); R(A) := R(B)[RK(C)] |
| 12-16 | ADD, SUB, MUL, DIV, POW | ABC | B RK, C RK | R(A) := RK(B) op RK(C) |
| 17 | UNM | ABC | B reg | R(A) := −R(B) (patched, §5.6) |
| 18 | NOT | ABC | B reg | R(A) := not R(B) |
| 19 | CONCAT | ABC | B, C reg | R(A) := R(B) .. … .. R(C) |
| 20 | JMP | AsBx | sBx | pc += sBx |
| 21-23 | EQ, LT, LE | ABC (test) | B RK, C RK | if (RK(B) op RK(C)) ≠ A then skip next |
| 24 | TEST | ABC (test) | B reg, C flag | if R(B) ⇔ C then R(A) := R(B) else skip next |
| 25 | CALL | ABC | B args+1, C results+1 | call R(A) |
| 26 | TAILCALL | ABC | B args+1 | tail call R(A) |
| 27 | RETURN | ABC | B results+1 | return R(A..A+B−2) |
| 28 | FORLOOP | AsBx | sBx | numeric for step |
| 29 | TFORLOOP | ABC (test) | C+1 results | generic for step (`nvar = C + 1`, `lvm.c:709-729`) |
| 30 | TFORPREP | AsBx | sBx | generic for setup |
| 31 | SETLIST | ABx | Bx | R(A)[Bx−Bx%32+i] := R(A+i), 1 ≤ i ≤ Bx%32+1 |
| 32 | SETLISTO | ABx | Bx | same with the count taken from the stack top |
| 33 | CLOSE | ABC | — | close upvalues ≥ R(A) |
| 34 | CLOSURE | ABx | Bx proto index | R(A) := closure of child Bx (followed by pseudo-instructions) |

## 4. Census of the ROM's chunks

All **(ROM)**, over all 163 chunks (135 `.dcsc`, 28 `.luac`), measured with a scratch undumper outside the repo.

### 4.1 Structure

- **Header:** byte-identical in all 163 (§2.2). **Trailing bytes:** none. File sizes 298 to 27 379 bytes.
- **Prototypes:** exactly one per chunk (the main function); **no nested prototypes** (maximum nesting 0).
- **Main function:** `nups` 0, `numparams` 0, `is_vararg` 0, `lineDefined` 0 in all 163; `maxstacksize` 6..42;
  up to 830 constants and 3031 instructions.
- **Debug info: stripped.** Line info size 0, no local variables, no upvalue names, in all 163. `source` is present
  in all 163 and is the string `=(none)` (size field 8), which is what the stock `luac -s` writes when it strips a
  function (`strip`, `luac/luac.c:145-155`, in the decompilation's source tree, not in the ROM).
- **Constants:** 15 320 in total: 9777 strings, 5543 numbers, no nil.
  - Numbers: 372 are not whole fx32 values (low 12 bits non-zero), 51 are negative, range −10 239 999 to
    40 960 000 (raw).
  - Strings: every one ends in NUL, none has an inner NUL or a byte below 0x20; 4 are empty; the longest is 53
    bytes. Bytes ≥ 0x80 occur in 69 strings of 2 files (`config/credits`, `config/ui`), all in 0xA1..0xFC, none in
    0x80..0x9F, which reads correctly as Latin-1 (é = 0xE9, ¿ = 0xBF; Windows-1252 agrees on this range).
  - No duplicate constants within a chunk.

### 4.2 Opcode histogram

Only **8 of the 35 opcodes** occur:

| Opcode | Instructions | Chunks | Notes |
|---|---|---|---|
| LOADK | 54 622 | 162 | |
| SETLIST | 11 876 | 163 | n = (Bx & 31) + 1 ranges 1..32; base (Bx & ~31) 0..192, so the highest index set is 224 |
| NEWTABLE | 11 763 | 163 | B 0..47 (array sizes `fb2int(B)` up to 224); C ∈ {0, 2, 3, 4, 5, 6, 7} |
| SETGLOBAL | 3 211 | 163 | 674 distinct names; no name is set twice in a chunk; none collides with a library global |
| GETGLOBAL | 2 839 | 19 | only names the same chunk has already set (the 15 puzzle layouts, 3 `TrackPieceLayout`, `config/challenges`) |
| SETTABLE | 756 | 7 | all in `.luac` (`cameras`, `caraudio`, `challenges`, `rewardShop`, `tracks`, `ui`, `vehicles`); key always a **string constant**; value 480× number constant, 53× string constant, 223× register |
| RETURN | 163 | 163 | exactly one per chunk, always the last instruction, always A = 0, B = 1 (no results) |
| LOADBOOL | 56 | 3 | B ∈ {0, 1}, **C = 0 always** (never skips) |

By kind: `.dcsc` use only LOADK, SETLIST, NEWTABLE, SETGLOBAL, GETGLOBAL (layouts only) and RETURN; SETTABLE and
LOADBOOL occur only in `.luac`.

**Absent:** MOVE, LOADNIL, any upvalue opcode, GETTABLE, SELF, all arithmetic (ADD…UNM), NOT, CONCAT, all jumps
and tests, CALL/TAILCALL, both for-loops, SETLISTO, CLOSE, CLOSURE. So **no chunk has closures, upvalues, calls,
loops, branches or arithmetic**: every chunk is straight-line table construction. This list is the evaluator's
whitelist.

### 4.3 Resulting values (model)

From the scratch model of §5 run over every chunk **(model)**:

- 11 763 tables (one per NEWTABLE, all reachable from the globals); no table is ever rehashed (each NEWTABLE
  presizes enough); 756 hash insertions with 220 main-position collisions.
- **Every numeric key is a whole fx32 value ≥ 1.0 in the array part**; no table has a numeric key in its hash
  part, and every list is dense (keys 1..n, no holes). 264 tables have unused array slots (B rounds up). Two
  tables are empty (`PieceDataCombo` for Sta and Des).
- 70 tables have string keys (all in the hash part) and **no table mixes string and numeric keys**. In 68 of the
  70, `next()` order differs from the order the keys were assigned in the code.
- Values stored: 41 331 numbers, 15 578 strings, 9 637 tables, 56 booleans, **no nil** (no SETLIST or SETTABLE
  stores nil).
- **Shared tables:** 503 tables are referenced from more than one place (in 18 chunks: the 15 puzzle layouts and the
  3 `TrackPieceLayout`, which put the same piece table into several folders via GETGLOBAL). No cycles. Deepest
  nesting 5 tables. Up to 314 globals per chunk.

## 5. Evaluation semantics

The evaluator needs exactly the 8 opcodes of §4.2 and the table code below. Anything else fails closed.

### 5.1 State

- **Registers** R(0)..R(maxstacksize−1) start as nil (`luaD_precall` clears the frame, `ldo.c:252-254`).
- **Globals:** the closure's global table is the state's (`f_parser` creates the closure with `gt(L)`,
  `ldo.c:460`); it was created as `luaH_new(L, 0, 4)` (`lstate.c:116`) and already holds the base/table/math
  library entries. GETGLOBAL/SETGLOBAL work on it like any table. Since the ROM's chunks never read a global they
  did not set and never set a library name (§4.2), an evaluator may start from an empty globals table and must fail
  closed on a GETGLOBAL of an unset name.
- **Main function shape.** `luaD_precall` calls `adjust_varargs` when `is_vararg ≠ 0` (`ldo.c:243-244`), which
  builds an `arg` table and moves the frame, and `f_parser` creates the main closure with **0 upvalues**
  (`luaF_newLclosure(L, 0, gt(L))`, `ldo.c:460`) whatever the prototype's `nups` says. The evaluator fails closed
  unless the main prototype has `is_vararg == 0` and `nups == 0` **(ROM: true for all 163)**.
- **No metamethods.** Every new table's metatable is the default metatable (`luaH_new`, `ltable.c:331`), which is
  an empty table whose own metatable is itself (`lstate.c:113-115`), so `fasttm` (`ltm.h:39-42`) finds no
  `__index`/`__newindex` and every get/set is a raw get/set.
- Garbage collection (`luaC_checkGC` after NEWTABLE) has no visible effect: no weak tables or finalizers are
  involved.

### 5.2 The whitelisted opcodes (`luaV_execute`, `lvm.c`)

| Opcode | Semantics | Code |
|---|---|---|
| LOADK | R(A) := K(Bx) | `lvm.c:445-448` |
| LOADBOOL | R(A) := boolean whose stored int **is B itself**; if C ≠ 0, skip the next instruction | `:449-453`. Booleans compare by that int (`luaO_rawequalObj`, `lobject.c:81-82`), so B outside {0, 1} would make a "true" unequal to true: fail closed unless B ∈ {0, 1} |
| NEWTABLE | R(A) := `luaH_new(fb2int(B), C)` (§5.4) | `:503-509`; `fb2int(x) = (x & 7) << (x >> 3)` (`lobject.h:326`), a 32-bit `int` shift. B is 9 bits, so the shift count `B >> 3` reaches 63: the result does not fit a non-negative `int` once `(B & 7) << (B >> 3) ≥ 2^31` (first at B = 236: `4 << 29`), and a count ≥ 32 is undefined in C. An evaluator computes the shift in 64 bits with the count checked, and fails closed when the array size or `2^C` exceeds its allocation limit (or C > 24, `"table overflow"`, `ltable.c:252-253`) **before** allocating |
| SETTABLE | `luaV_settable(R(A), RK(B), RK(C))` → raw set (§5.4) | `:499-502`, `luaV_settable` `:173-196`. R(A) not a table → `luaT_gettmbyobj` finds no `__newindex` and `luaG_typeerror` raises (`:187-188`): fail closed, as SETLIST |
| SETLIST | n = (Bx & 31) + 1; base = Bx & ~31; **for i = n down to 1**: `luaH_setnum(R(A), base + i) := R(A+i)` | `:738-756`. R(A) not a table → `runtime_check` makes `luaV_execute` return 0: fail closed |
| GETGLOBAL | R(A) := globals[K(Bx)] (`luaH_getstr`; nil if absent) | `:466-475` |
| SETGLOBAL | `luaV_settable(globals, K(Bx), R(A))` | `:489-493` |
| RETURN | end of the main chunk (results dropped by `lua_pcall(…, 0, …)`) | `:667-689` |

Note the **descending** insertion order of SETLIST: it does not matter for the array part, but it does decide the
node layout for any list items that land in the hash part (§5.4).

### 5.3 Numbers and keys

- A number is an `int` holding fx32, 20.12 fixed point (`src/vendor/lua/tm_prefix.h:9`): raw `0x1000` = 1.0.
  Constants are raw values (§2.3).
- **Integer keys are stored shifted.** `lua_number2int` is `n >> 12` (arithmetic shift, rounding toward −∞)
  (`ltable.c:53-55`). A number key whose raw value is `k << 12` is an "integer index" `k`
  (`luaH_get` `:471-483`, `arrayindex` `:120-128`). Keys stored by integer (`luaH_setnum` `:500-509`, the SETLIST
  path) are written as the number `k << 12`, and `luaH_next` hands array keys back as `(i+1) << 12`
  (`:158`). Every `<< 12` here (and the `<< 12` of the lookup quirk below) is a **32-bit wrapping** shift of an
  `int` (ARM `LSL`); the host model must wrap the same way.
- **What `t[1]` is.** Lua-side `t[1]` is the number with raw value `0x1000` (fx32 1.0). It is integer index 1:
  array slot 0 when the array part has at least one slot, else a hash node whose key is raw `0x1000`. From C it is
  `lua_rawgeti(L, t, 1)` (`lapi.c:503-511` → `luaH_getnum(t, 1)`), and through the game's helpers it is
  `LuaRef::get(0)` / `getNumber(0)` / `getString(0)`: the helpers add 1 (`src/lua/lua_ref.cpp:109-116,128-135,
  157-163`).
- **Array candidates:** integer index k with `k ≥ 1` and `(k−1) >> 24 == 0` (`MAXBITS` = 24 for 32-bit int,
  `ltable.c:42-49`). Zero, negative and non-whole keys always go to the hash part.
- **Lookup quirk (`luaH_getnum`, `ltable.c:438-451`).** For an integer index k outside the array part, the hash
  chain is searched from the main position of the number `k << 12`, and a node matches if its numeric key equals
  `k << 12` **or `k << 24`** (TM change, `:445`). So a table holding, say, the key with raw value `1 << 24`
  (fx32 4096.0) in the same chain can be returned for index 1. This affects lookups and overwrites (`luaH_set` goes
  through `luaH_get`), not iteration. **(model)** Unreachable in the ROM's chunks (no numeric key is in a hash part).
- `luaH_set` raises `"table index is nil"` for a nil key (`:492`); the NaN check (`:493`) can never fire for an
  int.

### 5.4 Tables (`ltable.c`)

A table has an **array part** (`sizearray` slots, Lua index 1..sizearray) and a **hash part** of `2^lsizenode`
nodes `{key, value, next}` (`Table`/`Node`, `lobject.h:289-306`), plus `firstfree`, a node index. With
`lsizenode = 0` the hash part is the shared one-node `dummynode` (`setnodevector`, `:249-270`).

- **`luaH_new(narray, lnhash)`** (`:328-341`): array of `narray` nil slots; `2^lnhash` empty nodes;
  `lnhash > 24` → `"table overflow"`; `firstfree` = last node (`:269`).
- **Main position** (`luaH_mainposition`, `:100-113`), with `size = 2^lsizenode`:
  - **string:** `hash & (size − 1)` (`hashstr` `:60`), with the string hash of §5.5;
  - **number:** `hashnum` (`:83-92`, TM change): convert the raw int to a 32-bit `float` (the game calls `_f_itof`),
    add `1.0f` (`_fadd`), take the float's 32-bit pattern as an unsigned int `u`, then `u % ((size − 1) | 1)`
    (`hashmod`, `:68`). Note the float is of the **raw** value (fx32 1.0 hashes as 4096.0f + 1);
  - **boolean:** `b & (size − 1)` (`hashboolean`, `:61`);
  - anything else (tables as keys): the object's address (`hashpointer`), which is not reproducible. **(ROM)** No
    table, boolean or function is used as a key; fail closed.
- **Insert (`newkey`, `:380-416`), Brent's variation.** Let `mp` be the new key's main position.
  1. If `mp`'s value is not nil: let `othern` be the main position of the key already at `mp`, and `n = firstfree`.
     - If `othern ≠ mp` (the occupant is not in its own main position): walk the chain from `othern` to the node
       whose `next` is `mp`, point it at `n`, copy the occupant (key, value, `next`) into `n`, clear `mp`'s `next`
       and value. The new key goes into `mp`.
     - Else: `n.next = mp.next`, `mp.next = n`, and the new key goes into `n`.
  2. Write the key into the chosen node (its value is still nil).
  3. Move `firstfree` down: while the key at `firstfree` is not nil, if `firstfree` is node 0 stop, else decrement
     (`:403-408`). If a node with a nil key was found, done.
  4. Otherwise the table is full: mark the new node's value `false`, **rehash** (below), look the key up again
     and set its value to nil (`:409-415`).
  Note step 3 tests the **key**, not the value: a node whose value was set to nil keeps its key and stays
  occupied.
- **Rehash** (`rehash` `:315-319`):
  - **Counting** (`numuse`, `:202-237`). Slices: `nums[0]` counts key 1, and `nums[i]` (i ≥ 1) counts keys in
    `2^(i-1)+1 ..= 2^i` (array slots `2^(i-1) .. 2^i − 1`, `:207-220`). Non-nil array values are counted into
    their slice; then every hash node with a non-nil value is counted in `ntotal`, and if its key is an array
    candidate k (§5.3) also into `nums[luaO_log2(k−1)+1]` (`:224-235`, which puts k = 1 into `nums[0]`). `narray`
    (input) = number of array-candidate entries. The key being inserted is counted too: `newkey` has set its
    value to `false` before calling `rehash`.
  - **Array size** (`computesizes`, `:181-199`): `a = nums[0]`, `n = 0` if `a > 0` else none. For
    `i = 1, 2, …` while `a < narray` and `narray ≥ 2^(i−1)`: if `nums[i] > 0`, `a += nums[i]`, and if
    `a ≥ 2^(i−1)` ("**at least** half" of the slots `1..2^i` used) then `n = i`, `na = a`. The new array size is
    `2^n` (0 if none), and `nhash = ntotal − na`. Examples: keys {2} → array size 2 (`nums[1] = 1 ≥ 2^0`);
    keys {1, 5} → array size 1 (the loop stops at i = 3 because `narray = 2 < 2^2`), 5 goes to the hash.
  - **Hash size:** `lsizenode = luaO_log2(nhash) + 1`, where `luaO_log2(x) = floor(log2(x))` for x ≥ 1 and −1 for
    0 (`lobject.c:47-71`). So the node part has `2^(floor(log2(nhash))+1)` nodes (nhash = 1 → 2, 3 → 4, 4 → 8),
    and an empty hash part is `2^0` = the dummy node.
- **Resize** (`:273-312`): grow the array first, build a new empty node vector, move array entries beyond a shrunk
  array into the hash with `luaH_setnum` in **ascending** index order, then re-insert the old hash nodes **from the
  last node down to node 0** with `luaH_set`. **Both loops skip nil values** (`:298`, `:307`): a node that kept a
  key with a nil value (see below) disappears in a rehash.
- `luaH_set` (`:486-497`) and `luaH_setnum` (`:500-509`) look the key up first (`luaH_get`/`luaH_getnum`). If it
  is found they return that slot and the caller overwrites it in place, the node layout unchanged. "Found" includes
  a **dead node** (key present, value nil) and an **array slot** `1 ≤ k ≤ sizearray` whatever its value: both are
  reused in place. Only an absent key calls `newkey`, and it does so **even when the value being stored is nil**
  (the caller writes nil into the new node afterwards): storing nil under an absent key still takes a node, moves
  `firstfree`, and can trigger a rehash (`:486-509`, `newkey` `:380-416`).
- **Dummy node.** With `lsizenode = 0` the table's node vector is the shared `dummynode`, and `firstfree` points at
  it. An insertion writes the key into it, finds `firstfree`'s key non-nil at node 0, and rehashes at once
  (`:403-411`); `resize` copies the dummy aside and clears it (`:281-288`). So the first hash insertion into a
  table created with C = 0 always rehashes.
- **(model)** In the ROM's chunks no rehash ever happens (§4.3), but the evaluator must implement it to fail
  closed correctly on other chunks or reproduce them.

### 5.5 Strings

- All strings are interned (`luaS_newlstr`, `lstring.c:72-87`): equal bytes ⇒ the same object, so string-key
  equality is byte equality (`luaH_getstr` compares objects, `ltable.c:457-465`).
- **Hash** (`lstring.c:74-78`), 32-bit unsigned arithmetic: `h = len`; `step = (len >> 5) + 1`; for
  `i = len, len − step, …` while `i ≥ step`: `h = h XOR ((h << 5) + (h >> 2) + byte[i − 1])`, where each byte is
  read as **unsigned** (`(unsigned char)(str[l1-1])`, `:78`), so bytes ≥ 0x80 add 128..255, not a negative value.
  Long strings hash only every `step`-th byte. `len` is the string's length without the NUL (`LoadString` passes
  `size − 1`, §2.4). The hash depends only on the bytes, so table layout is reproducible.
- The string table's own size and chaining (`newlstr`, `:51-69`) have no effect on table layout.

### 5.6 Patched behaviour outside the whitelist (for reference)

Not used by any ROM chunk; the evaluator rejects these opcodes. Recorded so that the patches are not forgotten
if the whitelist ever grows.

- ADD/SUB: plain int `+`/`−` on the raw values (`lvm.c:525-544`; overflow wraps on ARM).
- MUL: `FX_MUL(a, b) = ((s64)a × b + 0x800) >> 12` (`lvm.c:32,545-554`); DIV: NitroSDK `FX_Div` (`:33,555-564`),
  not reproduced here.
- **UNM:** the result is `−(x − 1)` = `1 − x` in raw units (`lvm.c:569-581`), so `−1.0` gives raw `−0x0FFF`. (Lua
  5.0's compiler folds a minus sign in front of a numeric constant into the constant, `luaK_prefix`,
  `lcode.c:577-580`, a file not in the ROM; that is why the ROM's chunks have negative constants and no UNM.)
- POW goes through a global `__pow`, which the game's math library no longer registers (`luaopen_math`, TM
  change in `lib/lmathlib.c`).
- Number ↔ string conversion is the game's own (`tm_number.c`): at most 5 fraction digits, truncated; no sign or
  exponent when reading.

### 5.7 Evaluator limits (tmds-core, not the game)

The game has no limits but its heap; a tool must stay bounded on any input. tmds-core's evaluator fails closed
(`LuaError::LimitExceeded`) past: 2^20 instructions; a **work budget** of 2^25 units, one per instruction, per
SETLIST element, per hash-chain node visited by a lookup or `newkey`, per `firstfree` step, and per array slot or
node a rehash visits, allocates or re-inserts (without it, a large array part rehashed over and over by keys that are
set and cleared costs billions of steps within the instruction limit); 2^18 tables; 2^21 array slots + nodes alive;
NEWTABLE hints above 2^16 slots or `C` > 16; a string constant over 2^16 bytes or 2^22 bytes of distinct strings;
and an **output bound**: the evaluator computes an upper bound on any rendering of the result (each table body is
rendered once; every entry, global and string counted with its widest escaping) and fails above 32 MiB, so a
chunk cannot make the canonical dump or the CLI's text and JSON explode (one long string stored in 65 536 slots).
**(ROM)** The 163 chunks use at most 8 346 work units and have output bounds of at most 606 420 bytes (largest
canonical dump 39 930 bytes). Every renderer and the
disassembler are iterative (no recursion on nesting depth); the disassembler shows a string's first 120 bytes and
`… (N bytes)`, and stops after 16 MiB with a `; ... truncated` line.

## 6. Iteration order

### 6.1 `next()` order (`luaH_next`, `ltable.c:154-171`; `lua_next`, `lapi.c:812-826`)

From a nil key: array slots 1..sizearray in index order (skipping nil values), each with key `(i+1) << 12`; then
nodes 0..size−1 in **node index order** (skipping nil values), each with its stored key. From a given key, the
walk resumes after that key's position (`luaH_index`, `:136-151`: an array index, or the node's position plus
`sizearray`); a key not in the table raises `"invalid key for 'next'"`. So the order is fully determined by the
array size and the node layout of §5.4: the sequence of insertions (SETTABLE in code order, SETLIST from the high
index down), each key's main position, the collision rule and `firstfree`.

### 6.2 The game's walk: `LuaRef::first` / `LuaRef::next`

`LuaRef::first` (`src/lua/lua_ref.cpp:174-181`) pushes the table and nil and calls `lua_next`; `LuaRef::next`
(`:183-190`) pushes the table and the previous key and calls `lua_next`. Both take the key from stack slot −2. A
loop ends when the returned key's type is nil (`topType`, `:192-220`, type 0). When `lua_next` returns 0 it has
popped the key, so slot −2 is the slot **below** the table; the loops end only because that slot is nil (at an
empty stack it is the nil "function entry" `stack_init` puts at the bottom, `lstate.c:72`). The game therefore
visits exactly the `lua_next` sequence of §6.1.

Other helpers: `LuaRef::count` and `inRange` (`:60-86`) use `luaL_getn` (`lib/lauxlib.c:301-318`: a numeric field
`n`, else a size set by `table.setn`, else the first k with `t[k+1]` nil), and only when that is 0 count the
entries with `lua_next`, where order does not matter. **(ROM)** No table has a key `"n"`. Everything else
(`get`, `getNumber`, `getString`, `getBool`, `getType`) indexes by key.

### 6.3 Consumers that walk with `first`/`next`

| Consumer | Table (script) | What the order decides |
|---|---|---|
| `trackLoaderLoadTrack`, `src/overlay2/ov002_track_loader.cpp:115-156` | `Track` (track `.dcsc`, `tracks/prebuild*`) | **order of the pieces** in the output vector (`:138-139`); each piece's Y uses the environment **as set so far** (`:136`), and the `Environment` row sets it (`:140-141`), so a piece row before the `Environment` row would use a stale value |
| `trackLoaderListFiles`, same file `:161-178` | `Track` | order of the file list sent to Download Play children |
| `raceSetupReadTrackInfo`, `src/race/race_setup.cpp:350-370` | `Track` | last row wins for repeated fields |
| `loadBlockShop` / `loadTrackShop` / `loadSkinShop`, `src/io/progression.cpp:487-563` | `BlockShop`, `TrackShop`, `SkinShop` | **order of the shop lists** (appended, `:511-512,536-537,560-561`) |
| `loadPlatformProgression` / `loadRaceProgression` / `loadPuzzleProgression`, `src/io/progression.cpp:423-485` | `*Progression` | nothing, entries are placed by their own index (last wins on a repeated index) |
| `CreditsScreen::makeTexts`, `src/overlay3/credits.cpp:92-118` | `credits` | **order and position of the credit lines** |
| `loadFonts`, `src/menus/ui_factory.cpp:55-81` | `font20`…`font48`.`glyphs` (`config/ui`) | **each glyph's cell number** (`cells[ch] = n++`, `:72-74`) |
| `TrackPieceCatalog::loadFolder`, `src/overlay2/ov002_track_piece_catalog.cpp:649-708`, with `addPiece` `:539-545` | `TopFolder`, `PillarList` and sub-folders (`TrackPieceLayout`) | **first wins** for a repeated piece id; walk order of sub-folders |
| `editorUiReadFolder`, `src/overlay2/ov002_editor_ui.cpp:1245-1339` | `TopFolder` (`TrackPieceLayout`, or `puz/<difficulty>/<n>-Layout`, `:1228-1240`) | order of `folders` (`:1286`), which the puzzle stock search walks (`editorUiOnPiecePlaced`, `:1175-1196`); first wins in `addPiece` (`:1334`) |
| `ShopBlockListScreen::readLayoutFolder`, `src/menus/shop_block_list_screen.cpp:342-373` | `TrackPieceLayout` folders | last wins for a repeated piece id |
| `TrackPieceCatalog::loadPieceData`, `src/overlay2/ov002_track_piece_catalog.cpp:557-597` | `PieceDataCombo/Start/Checkpoint/Finish` | last wins for a repeated piece id |
| `VehicleConfig::loadParams`, `src/car/vehicle_config.cpp:114-246` | `carParams`, `surfaceParams` (string keys) | index of each car in `carParams`/`carNames` (`:217-219`); lookups are by name (`getCarParams`, `:250-256`); surfaces by name |
| `VehicleAndTrackNames::loadVehicles` / `loadTracks`, `src/resources/early_template_copies.cpp:49-67` | `carParams`, `tracks` (string keys) | order of two name vectors; no reader of the vectors was found (only created and deleted, `src/core/front_end_mode.cpp:133-144`) |
| `CarMountedCamera::loadConfig` (`src/overlay2/ov002_car_mounted_camera.cpp:166-192`), `Chase1Camera::loadConfig` (`src/race/chase1_camera.cpp:251-272`), `Chase2Camera::loadConfig` (`src/race/chase2_camera.cpp:210-230`) | `cameras` (string keys) | nothing: the entry is matched by name |
| `carAudioLoadParams`, `src/overlay2/ov002_car_audio.cpp:218-245` (walk `:238`, per-entry reads after it) | `AudioParams` (string keys) | nothing: matched by name |
| `trackSceneLoadConfig`, `src/overlay2/ov002_track_scene.cpp:469-485` (walk `:478`, per-entry reads continue below) | `tracks` (string keys) | nothing: matched by name |

No game code reads `rewardShop`, `challenges` or the `screens/*Menu*` scripts by those names (searched the
decompilation); they are shown as plain data.

### 6.4 Answer: is the order visible?

**Yes.** The order of **lists** (integer keys) is visible to the game: piece order in every track (and, through
the Environment dependency, piece positions), shop list order, credit line order, font glyph cell numbers and
first/last-wins on repeated piece ids. The order of **string-keyed** tables reaches only internal vector indices and
name matches in the code found; no visible behaviour depends on it.

For the ROM's chunks the list order reduces to ascending index **(model)**: every list is dense and lives entirely
in the array part (§4.3), and `luaH_next` walks the array part in index order. In every `Track` table **(ROM)**
the `Environment` row comes before the first `TrackPiece` row (123 `Track` tables: 120 tracks + 3 prebuilds; the
rows present are `Environment`, `TimeOfDay`, `AuthorTime` (absent in 9), `LapCount` (absent in 1) and the pieces;
no chunk has an `AuthorName` row).

**Requirement for the evaluator:** reproduce §5.4 exactly (sizes from NEWTABLE, insertion order including
SETLIST's descending order, the three main-position hashes, Brent's collision rule, `firstfree`, rehash) and expose
each table's entries in `luaH_next` order. That costs little, makes the value tree's order the game's order for
any chunk (including string-keyed tables, whose order a tool may show), and is checked against the oracle (L2).
A shortcut such as "sort integer keys" would be right for the ROM but not in general (holes, keys in the hash part,
mixed tables).

## 7. Value model for tools

| Type | Occurs (ROM) | Representation |
|---|---|---|
| nil | never stored as a value (§4.3) | absence; a node keeping a key with a nil value is not shown (iteration skips it) |
| boolean | 56 values (from LOADBOOL B ∈ {0, 1}) | `bool` |
| number | 41 331 values | raw `i32`; show raw and as fx32 decimal (`raw / 4096`). Whether a field is fx32 or raw is decided by the consumer: most are fx32 and shifted `>> 12` for integers, but e.g. `AuthorTime` and the puzzle gold/silver/bronze targets are raw (`src/overlay2/ov002_track_loader.cpp:145`, `src/io/progression.cpp:479-481`) |
| string | 15 578 values | bytes; decode as Latin-1 for display (§4.1). Some numbers are stored as strings and parsed by the consumer with `strtod` (piece ids in `BlockShop`, the layouts and `PieceData`: `src/io/progression.cpp:495`, `src/overlay2/ov002_track_piece_catalog.cpp:603,664`) |
| table | 11 763 | a node with identity: **the value graph is a DAG** (503 shared tables, §4.3), so a tree view must show shared references (or duplicate them knowingly) and a JSON export must decide how; no cycles occur, but the model must not assume that |
| function, userdata, thread | never | rejected (no CLOSURE; GETGLOBAL of library names rejected, §5.1) |

Keys are strings (hash part) or whole fx32 numbers ≥ 1.0 (array part) in the ROM; a tool shows integer keys as
Lua indices (`raw >> 12`) and the game's 0-based helper index is that minus 1 (§5.3).

## 8. Open questions

1. ~~**Hash order is from a model.**~~ Settled: the game's own Lua (host-built) gives the same `next()` order as
   tmds-core for all 163 chunks, including the 70 string-keyed tables (§9).
2. **`_f_itof` and `_fadd` rounding.** `hashnum` converts the raw key with the game's software-float routines. For
   |raw| < 2^24 both the conversion and the addition of 1.0 are exact; beyond that the rounding mode of those two
   routines (not in the decompiled C sources; they are runtime-library binaries) decides the hash. The host oracle
   will use the host's IEEE round-to-nearest-even, which may differ. **(model)** Irrelevant to the ROM: no numeric
   key is ever stored in a hash node. Recommended default: round to nearest even, and have the oracle check only
   keys with |raw| < 2^24, flagging larger ones.
3. **Which compiler produced the chunks** (a `luac` with an `int` fx32 number type, given the constant pool and the
   header's test number): not in the ROM and not needed; the format is fully determined by the loader.
4. **`LuaRef::first` on an empty table.** With an empty table `lua_next` returns 0 at once, the game reads the
   slot below the table as the first key (§6.2), and `first` then pops three slots after a net push of one
   (`src/lua/lua_ref.cpp:174-181`), leaving the stack top below where it started. What follows depends on the
   game's stack state, not on the chunk; tools are not affected. **(model)** The only empty tables in the ROM's
   chunks are `PieceDataCombo` in `screens/Sta/PieceData` and `screens/Des/PieceData`, and those loops are guarded
   by `count()` (`src/overlay2/ov002_track_piece_catalog.cpp:563`), so the game never walks an empty table. A
   chunk edited by a tool should keep it that way: an empty table where a consumer walks it without a guard is
   undefined in the game.
5. **Unread scripts.** `rewardShop`, `challenges` and the `screens/*Menu*` scripts have no reader found under those
   names; how (or whether) the game uses them is not settled here.

## 9. Canonical dump (comparison format)

A text rendering of what a chunk leaves in its globals. tmds-core (`tmds_core::lua::canonical_dump`, CLI
`tmds lua eval --canonical`) and the game's own Lua run on the host (`tmds_oracle::lua::game_canonical_dump`) both
produce it independently; equal strings mean equal values, equal sharing and equal iteration order.

- One line per global **the chunk set** (SETGLOBAL targets), sorted by name bytes ascending: `<name>=<value>` and a
  newline. `<name>` uses the string escaping below without quotes. No trailing spaces; the dump ends with the last
  line's newline; an empty result is the empty string.
- Values:
  - nil `nil`; booleans `true` / `false`;
  - number `n:<decimal of the raw i32>`: the stored value (fx32 raw). A key is printed as the game's `lua_next`
    returns it, so the list key 1 is `n:4096` (§5.3);
  - string `s:"<bytes>"`: bytes 0x20..=0x7E other than `"` and `\` as themselves; every other byte, and `"` and `\`,
    as `\xHH` (two upper-case hex digits);
  - table, the first time it is reached: `t<id>{<k>=<v>,<k>=<v>,...}`, entries in exactly the order the game's
    `lua_next` returns them; later times: `t<id>` alone. `<id>` counts 1, 2, 3, ... in order of first reach during
    this depth-first, left-to-right walk (globals in sorted order; within an entry, key before value);
  - anything else: `?<type name>` (none occurs in the ROM).
- The oracle side finds "globals the chunk set" by comparing the globals before and after the run, so it can't see a
  global set to nil, or a library global set to the value it already had. No ROM chunk does either; a chunk that did
  would make the two dumps differ, not pass.
