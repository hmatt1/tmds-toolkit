"""blender --background --factory-startup --python change.py -- <block.glb> <folder>

Opens a block that we have saved, changes it as a person would, one thing at a time, and saves each with and without *Custom Properties*. Run by
`tests/blender.rs`; nothing is shown.
"""

import os
import sys

import bpy

source, folder = sys.argv[sys.argv.index("--") + 1 :]


def is_seen(o):
    return o.type == "MESH" and not o.name.endswith((" collision", " (distance)"))


def block():
    return next(o for o in bpy.data.objects if is_seen(o))


def untouched():
    pass


def corners():
    """What is higher than 3 m goes 2 m up."""
    for v in block().data.vertices:
        if v.co.z > 3:
            v.co.z += 2


def material():
    """A new green one, for the faces of the largest old one."""
    m = bpy.data.materials.new("Lawn")
    m.use_nodes = True
    shader = next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = (0.05, 0.6, 0.05, 1)
    shader.inputs["Metallic"].default_value = 0
    mesh = block().data
    mesh.materials.append(m)
    largest = largest_material()
    for p in mesh.polygons:
        if p.material_index == largest:
            p.material_index = len(mesh.materials) - 1


def largest_material():
    """The one that covers the most."""
    area = {}
    for p in block().data.polygons:
        area[p.material_index] = area.get(p.material_index, 0) + p.area
    return max(area, key=area.get)


def largest_picture():
    nodes = block().data.materials[largest_material()].node_tree.nodes
    return next(n.image for n in nodes if n.type == "TEX_IMAGE")


def picture():
    """Red and blue change places in the one that covers the most."""
    image = largest_picture()
    p = list(image.pixels)
    p[0::4], p[2::4] = p[2::4], p[0::4]
    image.pixels = p
    image.update()
    image.pack()


def photo():
    """Another one in its place, out of a .jpg, larger than the DS can have."""
    old = largest_picture()
    new = bpy.data.images.new("made", 1000, 600)
    new.pixels = [c for y in range(600) for x in range(1000) for c in (x / 1000, y / 600, 0.2, 1.0)]
    new.file_format = "JPEG"
    new.filepath_raw = os.path.join(folder, "photo.jpg")
    new.save()
    photo = bpy.data.images.load(new.filepath_raw)
    for m in block().data.materials:
        for n in m.node_tree.nodes:
            if n.type == "TEX_IMAGE" and n.image == old:
                n.image = photo


def renamed():
    block().name = "My own finish"


def copied():
    o = block()
    twin = o.copy()
    twin.data = o.data.copy()
    twin.location.x += 32
    o.users_collection[0].objects.link(twin)


def turned():
    """Turned, stretched and mirrored by hand, which has to be worked into the corners."""
    o = block()
    o.scale = (1, -1.5, 1)
    o.location.z += 1


for change in (untouched, corners, material, picture, photo, renamed, copied, turned):
    for ticked in (True, False):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=source)
        change()
        name = f"{change.__name__}{'' if ticked else '_unticked'}.glb"
        bpy.ops.export_scene.gltf(filepath=os.path.join(folder, name), export_format="GLB", export_extras=ticked)
print("CHANGED ALL")
