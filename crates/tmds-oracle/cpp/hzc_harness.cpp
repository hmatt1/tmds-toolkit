// Host glue for tmds-oracle (written for this project; not game code): the collision-mesh (.hzc) reference.
//
// Compiled with the game's own code, cut verbatim at build time out of src/collision/collision_mesh.cpp into
// $OUT_DIR/m3/m3_collision_mesh.inc (build.rs, m3_extracts): CollisionMesh's constructor and destructor, load (one
// host transformation: its C99 variable-length array becomes a std::vector, see build.rs), loadMaterials,
// parseMaterialValues with MaterialProperties::findFloat/findBool/findString and their helpers (propertyCount,
// resizeProperties, propertyAt, assignString, copyChars), and the four empty virtuals. The game's headers are used
// for CollisionMesh, MaterialProperties, CollisionGrid (collision_mesh.h, collision_grid.h), FileStream and
// NameId/NameTable (name_table.h); src/resources/name_tables.cpp and src/resources/pooled_string_pool.cpp are compiled
// whole, so material and property names go through the game's NameTable::normalize and are compared by id.
//
// Stand-ins of ours:
// - CollisionMesh::computeNormals: counts its calls only (normals are not compared: tmds-core computes none).
// - initCollisionGrid: stores the counts, origin and size as the game's does (its first nine statements,
//   src/collision/collision_grid.cpp); the derived scales (cellSize, cellsPerUnit, unitsPerCell) are left zero.
// - fileSystem: cpp/m3_fs.cpp. RefCounted / RefPtr / FileResource: cpp/m3_shims.h. MTX_Identity43: shim/game/nitro.h.
#include <nitro.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <string>
#include <vector>

#include "m3_shims.h"
#include "name_table.h"
#include "file_stream.h"
#include "collision_mesh.h"

static int g_normalsCalls;
static int g_gridCalls;

void CollisionMesh::computeNormals() { g_normalsCalls++; }

extern "C" void initCollisionGrid(CollisionGrid* self, const u32* dims, const VecFx32* min, const VecFx32* size) {
    g_gridCalls++;
    memset(self, 0, sizeof(*self));
    self->cellCount[0] = dims[0];
    self->cellCount[1] = dims[1];
    self->cellCount[2] = dims[2];
    self->origin.x = min->x;
    self->origin.y = min->y;
    self->origin.z = min->z;
    self->size.x = size->x;
    self->size.y = size->y;
    self->size.z = size->z;
}

// ---- the game's code (verbatim extracts, see the header comment) ----
#include "m3_collision_mesh.inc"
// ---- end of the game's code ----

static_assert(sizeof(CollisionVertex) == 12, "vertices are read as 12-byte VecFx32");
static_assert(sizeof(CollisionTriangle) == 6, "triangles are read as 6 bytes");
static_assert(sizeof(GridCellLink) == 4, "links are read as 4 bytes");

extern "C" {

struct TmdsHzcInfo {
    int ret;
    int normalsCalls;
    int gridCalls;
    unsigned nVerts;
    unsigned nTris;
    int hasCells;
    unsigned dims[3];
    int origin[3];
    int size[3];
    unsigned nLinks;
    unsigned nSurfaces;
    unsigned nMaterials;
};

CollisionMesh* tmds_hzc_new(void) { return new CollisionMesh(); }

void tmds_hzc_free(CollisionMesh* m) { delete m; }

// CollisionMesh::load(name) on a fresh mesh, with the call counts of the two stand-ins reset first.
int tmds_hzc_load(CollisionMesh* m, const char* name) {
    g_normalsCalls = 0;
    g_gridCalls = 0;
    return m->load(name);
}

void tmds_hzc_info(CollisionMesh* m, int ret, TmdsHzcInfo* out) {
    out->ret = ret;
    out->normalsCalls = g_normalsCalls;
    out->gridCalls = g_gridCalls;
    out->nVerts = (unsigned)m->vertices.size();
    out->nTris = (unsigned)m->triangles.size();
    out->hasCells = m->cells != 0;
    for (int i = 0; i < 3; i++) {
        out->dims[i] = m->grid.cellCount[i];
    }
    out->origin[0] = m->grid.origin.x;
    out->origin[1] = m->grid.origin.y;
    out->origin[2] = m->grid.origin.z;
    out->size[0] = m->grid.size.x;
    out->size[1] = m->grid.size.y;
    out->size[2] = m->grid.size.z;
    out->nLinks = (unsigned)m->cellLinks.size();
    out->nSurfaces = (unsigned)m->triangleSurfaces.size();
    out->nMaterials = (unsigned)m->materials.size();
}

const int* tmds_hzc_vertices(CollisionMesh* m) { return m->vertices.empty() ? 0 : &m->vertices[0].x; }
const unsigned short* tmds_hzc_triangles(CollisionMesh* m) {
    return m->triangles.empty() ? 0 : &m->triangles[0].v0;
}
const unsigned short* tmds_hzc_cells(CollisionMesh* m) { return m->cells; }
const unsigned short* tmds_hzc_links(CollisionMesh* m) {
    return m->cellLinks.empty() ? 0 : &m->cellLinks[0].triangle;
}
const short* tmds_hzc_surfaces(CollisionMesh* m) {
    return m->triangleSurfaces.empty() ? 0 : &m->triangleSurfaces[0];
}

// Material i's name as its NameId holds it (NULL for none).
const char* tmds_hzc_material_name(CollisionMesh* m, unsigned i) { return m->materials[i].name.c_str(); }

MaterialProperties* tmds_hzc_material_props(CollisionMesh* m, unsigned i) {
    return m->materials[i].properties.ptr;
}

// parseMaterialValues on its own: a fresh MaterialProperties filled from `str` (owned by the caller: free it with
// tmds_hzc_props_free).
MaterialProperties* tmds_hzc_props_parse(const char* str) {
    CollisionMesh* m = new CollisionMesh();
    MaterialProperties* p = new MaterialProperties();
    p->refCount = 1;
    m->parseMaterialValues(p, str);
    delete m;
    return p;
}

// Whether parseMaterialValues' conversion of a float value, (fx32)(atof(value) * 4096.0 + 0.5) (with the same atof
// the compiled game code calls: the host C library's), is defined: the double is finite and its truncation fits s32.
int tmds_hzc_float_in_range(const char* value) {
    double d = atof(value) * 4096.0 + 0.5;
    return d == d && d > -2147483649.0 && d < 2147483648.0;
}

void tmds_hzc_props_free(MaterialProperties* p) {
    if (--p->refCount == 0) {
        delete p;
    }
}

// kind: 0 floats, 1 bools, 2 strings.
unsigned tmds_hzc_props_count(MaterialProperties* p, int kind) {
    switch (kind) {
    case 0:
        return (unsigned)p->floats.size();
    case 1:
        return (unsigned)p->bools.size();
    default:
        return (unsigned)p->strings.size();
    }
}

// Property j's name (NULL for none) and, for floats and bools, its value.
const char* tmds_hzc_props_entry(MaterialProperties* p, int kind, unsigned j, int* value) {
    switch (kind) {
    case 0:
        *value = p->floats[j].value;
        return p->floats[j].name.c_str();
    case 1:
        *value = p->bools[j].value;
        return p->bools[j].name.c_str();
    default:
        *value = 0;
        return p->strings[j].name.c_str();
    }
}

// String property j's value bytes.
const char* tmds_hzc_props_string(MaterialProperties* p, unsigned j, size_t* len) {
    *len = p->strings[j].value.size();
    return p->strings[j].value.data();
}

}  // extern "C"
