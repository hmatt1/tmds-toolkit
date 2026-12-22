// Host glue for tmds-oracle (written for this project; not game code).
//
// Gives Rust a C ABI over the game's PackedFileIndex, compiled for the host from the decompilation
// ($TMDS_DECOMP_DIR/src/io/packed_file_index.cpp, see build.rs). The glue stays "dumb": it fills the index from flat
// byte buffers in the order FileSystem::openZip reads vfs.dat/vfs.bin (src/io/file_system.cpp) and calls the
// game's own PackedFileIndex::find. It has no lookup logic of its own.
//
// Bounds are checked on the Rust side (src/vfs_index.rs) before any of this runs: the game's code trusts its data.
#include <nitro.h>
#include <stdio.h>
#include <string.h>

#include <new>  // file_system.h uses placement new; the game's own file gets <new> through <vector>

#include "file_system.h"

static_assert(sizeof(PackedFileEntry) == 8, "PackedFileEntry must keep its 8-byte ROM layout on the host");
static_assert(sizeof(u32) == 4, "entryWords are 32-bit words");

namespace {

// A sequential reader over a byte buffer with dsRawFile::read's shape: it copies what is left, up to n bytes.
struct ByteReader {
    const unsigned char* cursor;
    size_t left;

    void read(void* dst, size_t n) {
        if (n > left) {
            n = left;
        }
        memcpy(dst, cursor, n);
        cursor += n;
        left -= n;
    }
};

// find returns &entryWords.data[wordIndex & 0x7fff]. Directories store wordIndex 0x7fff, so the pointer it gives for
// a directory lies past a 3457-word table. Sizing the table to hold index 0x7fff keeps that pointer inside the
// allocation on the host (out-of-range pointer arithmetic is undefined behaviour in C++); the extra words are never
// read. The table's size field is still set to the real count, as openZip does.
const int kMinWordCapacity = 0x8000;

}  // namespace

extern "C" {

// The three counts of vfs.dat, parsed as FileSystem::openZip does: up to 0x80 bytes, sscanf "%d, %d, %d\n".
// Returns sscanf's result. The buffer gets one extra zero byte so sscanf stays inside it whatever the input.
int tmds_oracle_vfs_dat_counts(const char* dat, size_t len, int* entryCount, int* wordCount, int* namesSize) {
    char buf[0x81];
    memset(buf, 0, sizeof(buf));
    memcpy(buf, dat, len < 0x80 ? len : 0x80);
    *entryCount = 0;
    *wordCount = 0;
    *namesSize = 0;
    return sscanf(buf, "%d, %d, %d\n", entryCount, wordCount, namesSize);
}

// A PackedFileIndex filled from vfs.bin's bytes, in openZip's order: root, entries, entryWords, names.
PackedFileIndex* tmds_oracle_index_load(const unsigned char* bin, size_t len, int entryCount, int wordCount,
                                        int namesSize) {
    int wordCapacity = wordCount > kMinWordCapacity ? wordCount : kMinWordCapacity;
    PackedFileIndex* index = new PackedFileIndex(entryCount, wordCapacity, namesSize + 2);
    ByteReader reader = {bin, len};
    reader.read(&index->root, index->entryByteSize());
    reader.read(index->getEntries(), (size_t)entryCount * index->entryByteSize());
    reader.read(index->getEntryWords(), (size_t)wordCount * index->wordByteSize());
    reader.read(index->getNames(), (size_t)namesSize);
    index->setEntryCount(entryCount);
    index->setEntryWordCount(wordCount);
    index->setNameCount(namesSize);
    return index;
}

// PackedFileIndex::find(path): the index of the returned word in entryWords, or -1 for a null result.
long long tmds_oracle_index_find(PackedFileIndex* index, const char* path) {
    u32* word = index->find(path);
    if (word == 0) {
        return -1;
    }
    return (long long)(word - index->getEntryWords());
}

// entryWords[i] through the game's accessor (the caller checks i against the word count).
unsigned int tmds_oracle_index_word(PackedFileIndex* index, unsigned int i) {
    return index->getEntryWords()[i];
}

void tmds_oracle_index_free(PackedFileIndex* index) {
    delete index;
}

}  // extern "C"
