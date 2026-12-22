/* The game's Lua allocator entry points, on the host, with a memory budget. Written for this project.
 *
 * The game's tm_prefix.h (src/vendor/lua/tm_prefix.h) routes Lua's l_realloc/l_free (lmem.c) to two functions
 * it declares as game_realloc(void*, unsigned) and game_free(void*): in the ROM those are the game's own
 * allocator stubs (0x02077208, 0x02077200). Here they are realloc/free with a size header and a budget, so that a
 * chunk cannot make the oracle use unbounded memory. Over budget, game_realloc returns NULL, which luaM_realloc
 * (lmem.c) turns into a Lua memory error (LUA_ERRMEM), the same path as the DS running out of heap.
 *
 * Not thread-safe on purpose: the Rust side runs one Lua state at a time under a lock (the game's lmathlib.c
 * also writes two statics in luaopen_math).
 *
 * `size` is `unsigned` because that is the game's declaration; Lua's request (lu_mem) is converted to it at the
 * call. Every request the oracle's input gate lets through is far below 4 GiB (see src/lua.rs), so on a 64-bit
 * host that conversion never truncates.
 */
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

void *game_realloc(void *block, unsigned size);
void game_free(void *block);
void tmds_lua_budget_reset(size_t limit);
size_t tmds_lua_budget_peak(void);

/* Header in front of every block: its size, padded to keep the block maximally aligned. */
typedef union {
    size_t size;
    long double align_ld;
    void *align_p;
    long long align_ll;
} BlockHeader;

static size_t g_limit;
static size_t g_used;
static size_t g_peak;

void tmds_lua_budget_reset(size_t limit) {
    g_limit = limit;
    g_used = 0;
    g_peak = 0;
}

size_t tmds_lua_budget_peak(void) {
    return g_peak;
}

void *game_realloc(void *block, unsigned size) {
    BlockHeader *old = block ? (BlockHeader *)block - 1 : NULL;
    size_t old_size = old ? old->size : 0;
    size_t new_used;
    BlockHeader *grown;
    if (size == 0) {
        /* luaM_realloc never asks for 0 bytes here (it calls l_free instead); treat it as a free. */
        game_free(block);
        return NULL;
    }
    new_used = g_used - old_size;
    if (size > g_limit || new_used > g_limit - size) {
        return NULL; /* over budget: Lua raises a memory error */
    }
    grown = (BlockHeader *)realloc(old, sizeof(BlockHeader) + (size_t)size);
    if (grown == NULL) {
        return NULL;
    }
    grown->size = size;
    g_used = new_used + size;
    if (g_used > g_peak) {
        g_peak = g_used;
    }
    return grown + 1;
}

void game_free(void *block) {
    BlockHeader *old;
    if (block == NULL) {
        return;
    }
    old = (BlockHeader *)block - 1;
    g_used -= old->size;
    free(old);
}
