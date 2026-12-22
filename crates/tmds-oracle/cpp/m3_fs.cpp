// Host glue for tmds-oracle (written for this project; not game code): the in-memory file table behind the M3
// glue's `fileSystem->open` (see cpp/m3_shims.h), and its C ABI for Rust (src/ffi.rs).
//
// Rust registers (path, bytes) pairs and keeps the bytes alive while the game code runs (all under one lock,
// src/m3.rs). A stream copies at most what is left of its file, as the game's streams return the bytes read
// (FileStream::read, src/io/file_stream.h). Every open (requested path, which file) and every read (file, offset,
// bytes asked, bytes given) is logged so the tests can compare the game's reads with tmds-core's field layout.
#include <nitro.h>
#include <string.h>

#include <string>
#include <vector>

#include "file_stream.h"
#include "m3_shims.h"

namespace {

struct Registered {
    std::string path;  // lower-cased
    const unsigned char* data;
    s32 len;
};

struct OpenLog {
    std::string path;  // as the game asked for it
    int file;          // -1: not registered
};

struct ReadLog {
    int file;
    s32 offset;
    s32 requested;
    s32 returned;
};

std::vector<Registered> g_files;
std::vector<OpenLog> g_opens;
std::vector<ReadLog> g_reads;

std::string lowerAscii(const char* p) {
    std::string s(p);
    for (size_t i = 0; i < s.size(); i++) {
        if (s[i] >= 'A' && s[i] <= 'Z') {
            s[i] = (char)(s[i] + 0x20);
        }
    }
    return s;
}

struct MemoryStream : FileStream {
    int file;
    s32 pos;

    explicit MemoryStream(int file_) : file(file_), pos(0) {}
    virtual BOOL isOpen() { return file >= 0; }
    virtual s32 read(void* buf, s32 size) {
        s32 n = 0;
        if (file >= 0 && size > 0) {
            const Registered& f = g_files[file];
            n = f.len - pos;
            if (n > size) {
                n = size;
            }
            // No memcpy for 0 bytes: an empty file's data pointer (a Rust empty slice's) need not be valid for C.
            if (n > 0) {
                memcpy(buf, f.data + pos, (size_t)n);
            } else {
                n = 0;
            }
        }
        ReadLog log = {file, pos, size, n};
        g_reads.push_back(log);
        pos += n;
        return n;
    }
    virtual s32 write(const void*, u32) { return -1; }
    virtual void close() { pos = 0; }
    virtual s32 getSize() { return file >= 0 ? g_files[file].len : 0; }
};

}  // namespace

static TmdsFileSystem tmdsFileSystem;
TmdsFileSystem* fileSystem = &tmdsFileSystem;

FileStream* TmdsFileSystem::open(const char* path, int) {
    std::string want = lowerAscii(path);
    int found = -1;
    for (size_t i = 0; i < g_files.size(); i++) {
        if (g_files[i].path == want) {
            found = (int)i;
            break;
        }
    }
    OpenLog log = {std::string(path), found};
    g_opens.push_back(log);
    return new MemoryStream(found);
}

extern "C" {

// Forgets every registered file and both logs.
void tmds_m3_fs_reset(void) {
    g_files.clear();
    g_opens.clear();
    g_reads.clear();
}

// Registers a file; `data` must stay valid until the next reset. Returns its index.
int tmds_m3_fs_add(const char* path, const unsigned char* data, int len) {
    Registered r = {lowerAscii(path), data, len};
    g_files.push_back(r);
    return (int)g_files.size() - 1;
}

unsigned tmds_m3_fs_open_count(void) { return (unsigned)g_opens.size(); }

// The i-th requested path (NUL-terminated, valid until the logs change) and the file it found (-1 none).
const char* tmds_m3_fs_open_path(unsigned i, int* file) {
    *file = g_opens[i].file;
    return g_opens[i].path.c_str();
}

unsigned tmds_m3_fs_read_count(void) { return (unsigned)g_reads.size(); }

void tmds_m3_fs_read(unsigned i, int* file, int* offset, int* requested, int* returned) {
    *file = g_reads[i].file;
    *offset = g_reads[i].offset;
    *requested = g_reads[i].requested;
    *returned = g_reads[i].returned;
}

}  // extern "C"
