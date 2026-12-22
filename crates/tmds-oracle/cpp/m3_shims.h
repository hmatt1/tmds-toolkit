// Host stand-ins shared by the M3 glue (written for tmds-oracle; not game code). See docs/oracle.md, "M3".
//
// - RefCounted / RefPtr: the game's counted objects and pointers, reduced to what the compiled game code uses
//   (`.ptr`, assignment from a new object, copies inside std::vector). The object is deleted when its count drops to 0.
// - FileResource<Tag>: CollisionMesh's base, reduced to an empty polymorphic base (the compiled code never touches it).
// - TmdsFileSystem / fileSystem: what `fileSystem->open(path, mode)` reaches in the compiled game code: an in-memory
//   file table filled from Rust (cpp/m3_fs.cpp). The game's own FileSystem (zip, thread, ROM FS) is not compiled.
#ifndef TMDS_ORACLE_M3_SHIMS_H
#define TMDS_ORACLE_M3_SHIMS_H

#include <nitro.h>

struct FileStream;

struct RefCounted {
    s32 refCount;
    RefCounted() : refCount(0) {}
    virtual ~RefCounted() {}
};

template <class T>
struct RefPtr {
    T* ptr;

    RefPtr() : ptr(0) {}
    RefPtr(T* p) : ptr(p) { retain(); }
    RefPtr(const RefPtr& other) : ptr(other.ptr) { retain(); }
    ~RefPtr() { release(); }
    RefPtr& operator=(T* p) {
        if (p != ptr) {
            T* old = ptr;
            ptr = p;
            retain();
            drop(old);
        }
        return *this;
    }
    RefPtr& operator=(const RefPtr& other) { return *this = other.ptr; }

  private:
    void retain() {
        if (ptr != 0) {
            ptr->refCount++;
        }
    }
    static void drop(T* p) {
        if (p != 0 && --p->refCount == 0) {
            delete p;
        }
    }
    void release() {
        drop(ptr);
        ptr = 0;
    }
};

template <class Tag>
struct FileResource : RefCounted {
    u8 loading;
    u8 loaded;
    FileResource() : loading(1), loaded(0) {}
};

struct TmdsFileSystem {
    // A stream over the registered file whose lower-cased path equals the lower-cased `path` (the game's
    // FileSystem::open lower-cases paths); an unopened stream (isOpen() FALSE, reads give 0) when none does.
    // Every call and every read is logged for the Rust side (cpp/m3_fs.cpp).
    FileStream* open(const char* path, int mode);
};

extern TmdsFileSystem* fileSystem;

#endif
