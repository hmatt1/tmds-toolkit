/* Glue for the Lua oracle. Written for this project; compiled with the game's Lua (build.rs, build_lua).
 *
 * tmds_oracle_lua_run does what the game does with a script, in the game's order, then walks what the chunk left
 * in the globals with lua_next and writes it out flat for the Rust side (src/lua.rs) to format:
 *
 * 1. LuaScript::LuaScript (src/lua/lua_script.cpp:42-51): lua_open, then luaopen_base, luaopen_table and
 *    luaopen_math, each followed by lua_settop(L, 0).
 * 2. (ours) snapshot the globals the libraries set, to tell the chunk's globals from theirs afterwards.
 * 3. ScriptFile::load (src/resources/script_file.cpp:78-90): a buffer one byte larger than the file; unless the
 *    first four bytes are the Lua signature, a NUL is appended and counted.
 * 4. LuaScript::run (src/lua/lua_script.cpp:73-85): luaL_loadbuffer, then lua_pcall(L, 0, 0, 0).
 * 5. ScriptLoader::load (src/lua/script_loader.cpp:21-34) then collects garbage: LuaScript::collectGarbage is
 *    lua_setgcthreshold(L, 0) (src/lua/lua_script.cpp:95-99).
 * 6. (ours) the walk, under lua_cpcall.
 *
 * Deviations, none of which can change what the walk sees:
 * - The panic function. The game installs onLuaPanic (returns 0) after opening the libraries, and its ldo.c then
 *   carries on after the panic (TM change: no exit), which is undefined. Here a panic function that aborts the
 *   process is installed right after lua_open and kept. A panic needs a Lua error outside protected mode: only an
 *   out-of-memory while opening the libraries or collecting garbage can cause one here.
 * - The chunk name given to luaL_loadbuffer is "chunk" (the game passes the script's name); it only appears in
 *   error messages.
 * - With fewer than 4 bytes the game compares bytes past the end of its buffer; here such a buffer is "not a
 *   signature" (NUL appended), which is what the game does unless those stray bytes happen to complete the
 *   signature.
 *
 * Output format (all integers little-endian u32), read by src/lua.rs:
 *   globals:  count, then count x (key value)           -- the globals table in lua_next order, keeping only
 *                                                          keys that are new or whose value is not rawequal to
 *                                                          the snapshot's
 *   tables:   for table id 1, 2, ...: count, then count x (key value), in lua_next order
 *   value:    'z' nil | 'b' u8 | 'n' i32 | 's' len bytes | 't' id | 'o' len type-name
 * Table ids are given in the order the walk first meets each table (globals first, then table by table); every
 * id given is walked, so the tables section has exactly as many tables as ids.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "lua.h"
#include "lualib.h"
#include "lauxlib.h"

void tmds_lua_budget_reset(size_t limit);
size_t tmds_lua_budget_peak(void);

/* The Lua signature, ESC "Lua" (src/vendor/lua/src/lundump.h:26, an internal header). */
static const char lua_signature[4] = {'\033', 'L', 'u', 'a'};

enum {
    TMDS_LUA_OK = 0,
    TMDS_LUA_STAGE_OPEN = 1,
    TMDS_LUA_STAGE_LOAD = 2,
    TMDS_LUA_STAGE_RUN = 3,
    TMDS_LUA_STAGE_WALK = 4
};

#define TMDS_LUA_MESSAGE_LEN 256

typedef struct TmdsLuaResult {
    int stage;
    int status;
    char message[TMDS_LUA_MESSAGE_LEN];
    unsigned char *out;
    size_t out_len;
    size_t peak_memory;
} TmdsLuaResult;

/* The walk's output never needs more than this; past it the walk fails rather than grow without bound. */
#define TMDS_LUA_OUT_MAX ((size_t)256 << 20)

typedef struct {
    unsigned char *p;
    size_t len;
    size_t cap;
    int failed;
} Out;

static void out_bytes(Out *o, const void *bytes, size_t n) {
    if (o->failed) {
        return;
    }
    if (n > TMDS_LUA_OUT_MAX - o->len) {
        o->failed = 1;
        return;
    }
    if (o->len + n > o->cap) {
        size_t cap = o->cap ? o->cap : 4096;
        unsigned char *p;
        while (cap < o->len + n) {
            cap *= 2;
        }
        p = (unsigned char *)realloc(o->p, cap);
        if (p == NULL) {
            o->failed = 1;
            return;
        }
        o->p = p;
        o->cap = cap;
    }
    memcpy(o->p + o->len, bytes, n);
    o->len += n;
}

static void out_u8(Out *o, unsigned v) {
    unsigned char b = (unsigned char)v;
    out_bytes(o, &b, 1);
}

static void put_u32(unsigned char *b, unsigned long v) {
    b[0] = (unsigned char)(v & 0xff);
    b[1] = (unsigned char)((v >> 8) & 0xff);
    b[2] = (unsigned char)((v >> 16) & 0xff);
    b[3] = (unsigned char)((v >> 24) & 0xff);
}

static void out_u32(Out *o, unsigned long v) {
    unsigned char b[4];
    put_u32(b, v);
    out_bytes(o, b, 4);
}

static size_t out_reserve_u32(Out *o) {
    size_t at = o->len;
    out_u32(o, 0);
    return at;
}

static void out_patch_u32(Out *o, size_t at, unsigned long v) {
    if (!o->failed && at + 4 <= o->len) {
        put_u32(o->p + at, v);
    }
}

/* Registry key of the globals snapshot (the address of this static is the light userdata key). */
static const char before_key = 'b';

typedef struct {
    Out out;
    unsigned long ntables;
} Walk;

/* Stack slots of the walk function. */
#define IDMAP 1 /* table -> id */
#define LIST 2  /* id -> table */
#define BEFORE 3

static void emit(lua_State *L, Walk *w, int idx) {
    int t = lua_type(L, idx);
    switch (t) {
    case LUA_TNIL:
        out_u8(&w->out, 'z');
        break;
    case LUA_TBOOLEAN:
        out_u8(&w->out, 'b');
        out_u8(&w->out, (unsigned)lua_toboolean(L, idx));
        break;
    case LUA_TNUMBER:
        /* lua_Number is the game's int (fx32 raw value). */
        out_u8(&w->out, 'n');
        out_u32(&w->out, (unsigned long)(unsigned int)lua_tonumber(L, idx));
        break;
    case LUA_TSTRING: {
        size_t n = lua_strlen(L, idx);
        out_u8(&w->out, 's');
        if (n > 0xffffffffu) {
            w->out.failed = 1;
            break;
        }
        out_u32(&w->out, (unsigned long)n);
        out_bytes(&w->out, lua_tostring(L, idx), n);
        break;
    }
    case LUA_TTABLE: {
        unsigned long id;
        lua_pushvalue(L, idx);
        lua_rawget(L, IDMAP);
        if (lua_isnil(L, -1)) {
            id = ++w->ntables;
            lua_pushvalue(L, idx);
            lua_pushnumber(L, (lua_Number)id);
            lua_rawset(L, IDMAP);
            lua_pushvalue(L, idx);
            lua_rawseti(L, LIST, (int)id);
        } else {
            id = (unsigned long)lua_tonumber(L, -1);
        }
        lua_pop(L, 1);
        out_u8(&w->out, 't');
        out_u32(&w->out, id);
        break;
    }
    default: {
        const char *name = lua_typename(L, t);
        size_t n = strlen(name);
        out_u8(&w->out, 'o');
        out_u32(&w->out, (unsigned long)n);
        out_bytes(&w->out, name, n);
        break;
    }
    }
}

static int snapshot_globals(lua_State *L) {
    lua_settop(L, 0);
    lua_pushlightuserdata(L, (void *)&before_key);
    lua_newtable(L);
    lua_pushnil(L);
    while (lua_next(L, LUA_GLOBALSINDEX) != 0) { /* key -2, value -1 */
        lua_pushvalue(L, -2);
        lua_insert(L, -2);  /* ..., before, key, key, value */
        lua_rawset(L, -4);  /* before[key] = value */
    }
    lua_rawset(L, LUA_REGISTRYINDEX);
    return 0;
}

static int walk(lua_State *L) {
    Walk *w = (Walk *)lua_touserdata(L, 1);
    size_t at;
    unsigned long n;
    unsigned long id;
    lua_settop(L, 0);
    luaL_checkstack(L, 16, "tmds-oracle walk");
    lua_newtable(L); /* IDMAP */
    lua_newtable(L); /* LIST */
    lua_pushlightuserdata(L, (void *)&before_key);
    lua_rawget(L, LUA_REGISTRYINDEX); /* BEFORE */
    if (!lua_istable(L, BEFORE)) {
        return luaL_error(L, "tmds-oracle: no globals snapshot");
    }

    at = out_reserve_u32(&w->out);
    n = 0;
    lua_pushnil(L);
    while (lua_next(L, LUA_GLOBALSINDEX) != 0) { /* 4: key, 5: value */
        lua_pushvalue(L, 4);
        lua_rawget(L, BEFORE); /* 6: the value before the chunk ran */
        if (lua_isnil(L, 6) || !lua_rawequal(L, 6, 5)) {
            emit(L, w, 4);
            emit(L, w, 5);
            n++;
        }
        lua_settop(L, 4);
    }
    out_patch_u32(&w->out, at, n);

    for (id = 1; id <= w->ntables && !w->out.failed; id++) {
        lua_rawgeti(L, LIST, (int)id); /* 4: the table */
        at = out_reserve_u32(&w->out);
        n = 0;
        lua_pushnil(L);
        while (lua_next(L, 4) != 0) { /* 5: key, 6: value */
            emit(L, w, 5);
            emit(L, w, 6);
            n++;
            lua_settop(L, 5);
        }
        out_patch_u32(&w->out, at, n);
        lua_settop(L, BEFORE);
    }
    return 0;
}

static int abort_on_panic(lua_State *L) {
    const char *m = lua_tostring(L, -1);
    fprintf(stderr, "tmds-oracle: Lua panic (error outside protected mode): %s\n", m ? m : "?");
    abort();
    return 0;
}

static void take_message(lua_State *L, TmdsLuaResult *res) {
    const char *m = lua_tostring(L, -1);
    if (m != NULL) {
        strncpy(res->message, m, TMDS_LUA_MESSAGE_LEN - 1);
        res->message[TMDS_LUA_MESSAGE_LEN - 1] = '\0';
    }
    lua_pop(L, 1);
}

int tmds_oracle_lua_run(const unsigned char *chunk, size_t len, size_t memory_limit, TmdsLuaResult *res) {
    /* The libraries a script of the game gets, in its order; each leaves its table on the stack. */
    static const lua_CFunction libraries[] = {luaopen_base, luaopen_table, luaopen_math};
    lua_State *L;
    char *buf;
    size_t size, i;
    int status;
    Walk w;

    memset(res, 0, sizeof *res);
    memset(&w, 0, sizeof w);
    tmds_lua_budget_reset(memory_limit);

    /* 1. LuaScript::LuaScript */
    L = lua_open();
    if (L == NULL) {
        res->stage = TMDS_LUA_STAGE_OPEN;
        strcpy(res->message, "lua_open failed");
        return res->stage;
    }
    lua_atpanic(L, abort_on_panic);
    for (i = 0; i < sizeof libraries / sizeof libraries[0]; i++) {
        libraries[i](L);
        lua_settop(L, 0);
    }

    /* 2. snapshot */
    status = lua_cpcall(L, snapshot_globals, NULL);
    if (status != 0) {
        res->stage = TMDS_LUA_STAGE_OPEN;
        res->status = status;
        take_message(L, res);
        lua_close(L);
        return res->stage;
    }

    /* 3. ScriptFile::load */
    buf = (char *)malloc(len + 1);
    if (buf == NULL) {
        res->stage = TMDS_LUA_STAGE_OPEN;
        strcpy(res->message, "out of host memory for the chunk buffer");
        lua_close(L);
        return res->stage;
    }
    if (len > 0) {
        memcpy(buf, chunk, len);
    }
    size = len;
    if (!(len >= 4 && memcmp(buf, lua_signature, 4) == 0)) {
        buf[size] = 0;
        size++;
    }

    /* 4. LuaScript::run */
    status = luaL_loadbuffer(L, buf, size, "chunk");
    if (status == 0) {
        status = lua_pcall(L, 0, 0, 0);
        if (status != 0) {
            res->stage = TMDS_LUA_STAGE_RUN;
        }
    } else {
        res->stage = TMDS_LUA_STAGE_LOAD;
    }
    if (status != 0) {
        res->status = status;
        take_message(L, res);
        free(buf);
        res->peak_memory = tmds_lua_budget_peak();
        lua_close(L);
        return res->stage;
    }
    free(buf);

    /* 5. ScriptLoader::load -> LuaScript::collectGarbage */
    lua_setgcthreshold(L, 0);

    /* 6. walk */
    status = lua_cpcall(L, walk, &w);
    res->peak_memory = tmds_lua_budget_peak();
    if (status != 0 || w.out.failed) {
        res->stage = TMDS_LUA_STAGE_WALK;
        res->status = status;
        if (status != 0) {
            take_message(L, res);
        } else {
            strcpy(res->message, "walk output too large or out of host memory");
        }
        free(w.out.p);
        lua_close(L);
        return res->stage;
    }
    lua_close(L);
    res->out = w.out.p;
    res->out_len = w.out.len;
    if (res->out == NULL) {
        /* An empty result still needs a valid pointer for the Rust side; "no globals" is 4 zero bytes. */
        res->out = (unsigned char *)calloc(4, 1);
        res->out_len = res->out ? 4 : 0;
        if (res->out == NULL) {
            res->stage = TMDS_LUA_STAGE_WALK;
            strcpy(res->message, "out of host memory");
        }
    }
    return res->stage;
}

void tmds_oracle_lua_free(unsigned char *p) {
    free(p);
}
