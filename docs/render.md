# tmds-render: DS-style renderer

`crates/tmds-render` draws a model the way the DS 3D engine does, as specified in
[formats/nds-3d.md](formats/nds-3d.md) (section numbers § below refer to it). It uses wgpu 30 (the version tmds-app
uses) and runs natively (Vulkan, DX12, Metal, GL) and in the browser (WebGPU only, no WebGL2). It does not depend on
`tmds-core`: its input types are its own, and an adapter converts decoded NSBMD data into them.

**Without a GPU.** Everything that draws is behind the feature `gpu`, which is on unless somebody says `default-features = false`. What is left are the types, the presets, the formulas and the checks, without wgpu:
that is what `tmds-models` and `tmds` need.

## Using it

- **Input** (`model.rs`): `RenderModel { meshes, materials, textures }`.
  - `Mesh`: material index, `matrix` (vertex command space → model root: `Scale(posScale) · NodeSRT`, row-vector
    DS convention), `normal_matrix` (node rotation only, no scale), `billboard` (`BB` node), and `primitives` as the
    display list has them (`Triangles`, `Quads`, `TriangleStrip`, `QuadStrip`, vertices in command order). The
    renderer assembles polygons with the DS's rules (§3).
  - `Vertex`: `position` as sent (fx16 as a real value); `normal: Some` whenever a `NORMAL` was sent (texgen 2 reads
    it); `lit` when `NORMAL` is the last colour-setting command before the vertex (its colour comes from lighting);
    `color: Some` when `COLOR` was; neither → the material's diffuse if its `DIF_AMB` vertex-colour bit is set, else
    white. `texcoord: None` when no `TEXCOORD` was sent in the shape.
  - `Material`: every attribute of `DIF_AMB`, `SPE_EMI`, `POLYGON_ATTR` (`set_dif_amb`, `set_spe_emi`,
    `set_polygon_attr` decode the register values) and the texture binding: texture index, repeat/flip, texgen, the
    texture matrix the material loads (real values, fx32/4096), and `envmap` for shapes drawn under the SBC's
    `ENVMAP` (the renderer then builds the ENVMAP texture matrix per frame from the vector matrix, §7.3).
  - `RgbaTexture`: RGBA8, alpha = texel alpha scaled to 0-255; the renderer converts back to 5 bits.
- **Scene** (`scene.rs`): four lights (world-space directions, 5-bit colours), shininess and toon tables, fog, clear
  colour and alpha, camera (look-at + perspective), the visual's base transform (`ModelTransform`, incl.
  `swap_culling`), debug view, wireframe.
- **Presets** (`presets.rs`): `Preset::{Neutral, CarViewer, Race(RaceConfig)}`. `preset.scene(camera)` builds the
  scene; call `preset.update(&mut scene)` after every camera move (the car viewer moves lights 0 and 1, the race
  lights 1 and 2, from the camera's horizontal forward, §10.3); `preset.edit_materials(kind, &mut materials)`
  applies `Model::setupMaterials` (§10.2) with the preset's colour slots (`ModelKind::from_path`). `apply_lamps`
  implements `LampMaterial` (§11) for race cars and start gates; the car viewer and shops have no lamps.
  `RaceConfig::default()` holds stand-ins for when `config/tracks` is not at hand (the locals `setupMaterials` initialises before reading the slots);
  real race colours come from `config/tracks`.
- **GPU** (`Renderer`): `Renderer::new(&device, &queue)` (e.g. egui-wgpu's device; one per device is enough),
  `upload(&RenderModel)` → `GpuModel`, `create_target(w, h)` → `OffscreenTarget` (colour `Rgba8Unorm` +
  depth/stencil), `upload_texture(&RgbaTexture)` → `GpuImage` (below), `render(&target, &model, &scene)`, `read_rgba(&target).await` (natively it blocks, for at most `READBACK_TIMEOUT`, 30 s, then
  `RenderError::GpuTimeout`; on the web it only awaits the browser). The colour view
  (`target.color_view()`) can be registered with egui-wgpu as a native texture; use nearest filtering. Materials can
  be edited after upload (`GpuModel::materials_mut`).
- **Limits and GPU errors.** `upload` first runs `validate_model` (below), then checks every buffer and texture
  against the device's `limits()` (`max_buffer_size`, `max_texture_dimension_2d`) before creating it; `create_target`,
  `render` and `read_rgba` check theirs too (`RenderError::{TooLarge, BufferTooLarge, TextureDims, TargetSize}`).
  The limits (`tmds_render::limits`, each with the ROM's maximum and an 8× margin asserted by tmds-app's corpus
  test) keep the triangle (36 MiB) and wireframe (72 MiB) buffers inside WebGPU's default 256 MiB. The GPU calls of
  `upload`, `create_target` and `render` run inside out-of-memory and validation error scopes; `take_error()` returns
  the first error they caught (without blocking: on the web a scope resolves a frame or so later); it is kept until read,
  however many calls follow. Each model, overlay and target
  also holds what became of its own calls (`work()`: `error()`, `pending()`; a target's last frame: `frame()`), so views
  that share a renderer see only their own errors, however late, and a dropped one's are gone with it. `poll_errors(&waker)`
  looks for news. Buffers are filled with `queue.write_buffer`, not mapped at creation, so one that cannot be
  allocated is such an error and not a panic. `GpuHealth::install(&device)`
  replaces wgpu's uncaptured-error handler (which panics on native) and sets a device-lost callback, so the app can
  show both instead of crashing.
  The buffer of the per-draw uniforms belongs to the renderer: if a larger one does not fit, the frame that needs it fails
  (`RenderError::DrawBuffer`, or on the web the target's `frame()`), and later ones start from a small buffer again. That many
  slots are not asked for again until `Renderer::retry`, which the app calls when something else is shown.
- **Freeing memory.** Dropping a `GpuModel`, `GpuImage`, `GpuOverlay` or `OffscreenTarget` destroys its buffers and textures at once.
  In a browser, dropping the handles alone frees nothing until the garbage collector runs. Frames already submitted
  still finish. Whoever has registered a target's colour view elsewhere (egui) must replace or free that texture before
  the next submission that would draw it.
- **Scenes** (M4): `render_scene(&target, &[DrawInstance { model, transform, materials, texture, shadow }], &scene, &overlays)`
  draws any number of uploaded models in one frame with one depth buffer (and one stencil, so the polygon-ID rule
  holds across instances). Each instance has its own `ModelTransform` (model → world, incl. `swap_culling`) and
  optionally its own materials (`Some(&[Material])`, the model's length; texture bindings stay the upload's), e.g.
  the start gate's lamps on one of several pieces that share a model; one upload serves every instance.
  `texture: Some((k, &image))` draws a separately uploaded `GpuImage` in place of the model's texture `k`, of any size
  (coordinates are in texels): a car's 16 skins are one model and 16 images. `shadow: true` draws the model as a shadow
  volume (below).
  **Crowds:** `render_crowd` takes `Crowd { model, places, materials, texture, before }` as well: one model at up to 65 536 places
  (`limits::MAX_CROWD_PLACES`), each turned, moved and, if wanted, tinted, in as many draws as the model has meshes. A place is 52 bytes in one
  vertex buffer, and the shader does with it what `plan_instance` does for the others. No scale, no billboards, no shadow volumes, and translucent
  pixels come mesh by mesh. `tests/crowd.rs` compares it with the same models one by one.
  Both are in `Many`, with **strands** (`strands.rs`): thousands of driven lines in buffers of 65 536 points each, one draw for each buffer and nothing sorted. A point is a place and its step, 16 bytes, and 4 for its colour,
  which can be written anew alone. Two points are joined if the second one has a later step, so any number of lines can lie one after the other. They are thin, of one width on the screen, write no depth, and get denser where
  many are over each other. A part by steps, a trail that fades, and what is left behind something are as for ribbons. They are drawn after the overlays and before the ribbons. `tests/strands.rs` looks at them pixel by pixel.
  `DrawInstance::tint` colours a single model as `CrowdPlace::tinted` does one of a crowd.
  `Scene::model` is not used: overlays are drawn in world space (`p · draw.matrix · view · projection`). **The
  caller decides the order; nothing is sorted**: opaque pixels are drawn first and translucent ones after them, both in
  list order. Where two translucent pixels with the same polygon ID overlap, the first in the list shows (deviation 21),
  so pass the instances in the game's draw order. Before any GPU work `validate_instances` checks the counts
  (`limits::MAX_INSTANCES` = 8192, `limits::MAX_SCENE_MESHES` = 2¹⁵ over all instances; a track has at most 641
  instances, ≤ 10 897 meshes: 127 pieces with up to four pillar parts each, and 6 for sky, ground and
  surroundings, all with the ROM's largest model's 17 meshes; a unit test derives it, and tmds-app's ROM tests measure
  2 196 meshes for the worst track the catalog allows and 200 instances, 597 meshes for the largest built-in one), each material override's length and that every transform is finite
  (`RenderError::{TooLarge, BadInstance}`); the per-draw uniforms (one 256-512-byte slot per drawn mesh, a second
  for meshes that can be translucent: at most 32 MiB) are checked against `max_buffer_size` (and `u32::MAX`, the
  range of a dynamic offset) before the buffer grows, to the next power of two or, when only that fits, to exactly
  the slots needed. Their bytes are assembled in one buffer the renderer keeps, not a new one per frame. Repeated pipeline, texture, stencil and vertex-buffer state is not re-sent between draws.
  `render`/`render_with_overlays` are the one-instance case (`Scene::model` as its transform). A viewer whose camera
  leaves the track must enlarge the sky itself (tmds-app's `tracks::fit`): as in the game, the sky is depth
  tested and would hide what is farther away than it.
- **Track scenes** (`track.rs`, [formats/tracks.md](formats/tracks.md) §4): the game's draw orders (ground 4, sky
  11, surroundings 21; `Layer::sortVisuals` is ascending and stable), the race clip planes (1.0, 1400.0) and aspect;
  the **sky** per frame: `sky_transform(eye, sin, cos)` = scale (0x1B85, 0x1800, 0x1B85), rotation about Y by the
  sine table's pair for the sky angle (`math::rot_y_fx`, the caller looks the pair up), translation (eye x, 0,
  eye z), and `advance_sky_angle` (+speed, back to 0 at 0x6488); the **ground** as a `RenderModel`:
  `ground_model(texture, groundColor)` builds `GroundParticles::draw`'s 25 quads (scale in the mesh matrix,
  translations in the vertices, the vertex colour, the texture coordinates that wrap to −1792 texels, no lights,
  both faces, fog on, repeat) and `ground_transform(eye y)` sinks it by `clamp((y − 0x2666) >> 2, 0, 0x2000)` per
  frame. The lights that follow the camera (§4.6) are the race preset's `update` (light 1 colour 6, light 2 colour
  12 from the camera's horizontal forward), called after every camera move. **Depth**: the game gives the sky
  nothing special (an ordinary visual, depth-tested and written, W-buffer "less"); it is unfogged because its
  materials keep no fog bit (§10.2), and it hides nothing because it is ≈ 1150 units away, inside the 1400 far
  plane, centred under the camera. The renderer draws it the same way, before the track.
- **Headless**: `render_to_rgba(w, h, &model, &scene).await` (creates its own device) and, natively,
  `render_to_rgba_blocking`. `create_gpu()` gives a windowless device with its instance and adapter,
  `create_device()` the device, queue and adapter description. `RgbaImage::to_png()` writes an
  uncompressed PNG (no dependency); `RgbaImage::is_uniform()` tells an empty render.
- **CPU-side checks**: `validate_model(&RenderModel)` runs the upload's checks without a GPU and counts meshes,
  vertices, DS polygons, triangles, wireframe edges and texels, in closed form per primitive and checking each limit
  as the counts grow. Primitive assembly (`formula::polygon_iter`) yields fixed-size polygons without allocating.
- **Adapter**: tmds-core's `nsbmd` → these types lives beside it (`crates/tmds-models/src/adapter.rs`),
  so this crate stays free of tmds-core. It binds textures in the game's load context and writes the bound
  `texImageParam`, `magW`, `magH` onto the material data (`bindTextures`), applies the preset's load-time material
  edits and, in the race, the lamps to that data before running the SBC (so the MAT masks and alpha test act as in
  the game), and makes one mesh per draw with the registers it sends. Shapes and textures are decoded once per model
  (identical image/palette decodes shared, charged to tmds-core's `DecodeBudget`); meshes, vertices, triangles,
  textures and texels are checked against these limits before each mesh is built; errors are capped. Register
  encoders `Material::dif_amb()` / `spe_emi()` / `polygon_attr()` let it reuse `presets::apply_material_edits` on
  raw registers.
- **Views**: `ViewMode::{Shaded, Normals, VertexColors, Uvs, Texture}`; `Wireframe::{Off, Overlay, Only}` draws the
  outlines of the DS polygons (quads as quads, not the split triangles).
- **Lines with a thickness** (`ribbon.rs`, M13): an overlay whose pieces know their way up and their steps is drawn as a ribbon, with a width on the screen or in the world and colours by a value ([studio/lines.md](studio/lines.md)).
- **Line overlays** (`overlay.rs`, M3): `LineOverlay { lines: Vec<Line { a, b, color } > }` with helpers `add_box`
  (axis-aligned box: footprint grid cells), `add_box_corners` (any 8 corners: a rotated trigger box) and
  `add_triangle`; `surface_color(value)` colours a collision triangle's surface value (the car's `SurfaceType`
  0..11, `formats/hzc.md` §5; −1 and out-of-range values get their own colours; the palette is ours, the game has
  none). Lines are in the model's root space (the space `Mesh::matrix` maps into; for the block viewer fx32/4096,
  the same units as the model). `upload_overlay(&LineOverlay)` → `GpuOverlay`;
  `render_with_overlays(&target, &model, &scene, &[OverlayDraw { overlay, matrix, depth_test }])` draws them after
  the model: each point `p` at `p · matrix · ModelTransform · view · projection` (`matrix`, e.g. a piece rotation,
  changes per frame without re-uploading), depth-tested against the model without writing depth (`depth_test: true`,
  hidden behind it) or always drawn (`false`), alpha-blended by the colour's alpha. Same rules as the model path:
  `validate_overlay` checks the count (`overlay::limits::MAX_OVERLAY_LINES` = 2²⁰ lines, 32 MiB; the block viewer's
  largest is a 10 080-cell collision grid, 120 960 lines) and that every coordinate is finite before anything is
  allocated (`RenderError::{TooLarge, BadOverlay}`), the buffer is checked against `max_buffer_size`, at most
  `MAX_OVERLAY_MATRICES` (256) different matrices per frame (overlays with the same one share its uniform slot, so any number of lines in world space fits), and the GPU calls run inside the renderer's error scopes. An empty model
  (`upload(&RenderModel::default())`) draws overlays alone.
  `LineOverlay::fill(corners, color)` adds **filled triangles** (M17): seen from both sides, drawn before the overlay's lines in the order they were added, with
  the same depth test and blending, and no depth of their own. At most as many as lines. A ribbon has none.

- **Pictures over the frame** (`over.rs`, M14): `draw_over(&target, &[OverDraw { image, part, at, room }])` draws uploaded pictures (`upload_texture`), or parts of them, over a finished frame, at places given in pixels of a
  DS screen. `OverFit` lays that screen into a frame of any size; `room` says where, if the shape differs. A text is one draw for each letter, out of one picture. A DS pixel keeps sharp sides at any scale
  ([formats/race-display.md](formats/race-display.md) 4). At most `over::limits::MAX_OVER_DRAWS` (4096) a call. What the GPU says about it belongs to the target's frame, like the frame itself.

## Frame structure

1. Pass A: clear colour, depth (1.0), stencil (0) and a W target; draw the opaque pixels (final alpha 31) of every
   drawable mesh that is not depth-equal, in model order (in a scene: instance by instance, in list order),
   writing each pixel's view distance W.
2. Copy the W target to a sampled texture.
3. Pass B: depth-equal opaque meshes; then translucent pixels (final alpha 1-30) of meshes that can produce them,
   in the same order as pass A, alpha-blended; then the wireframe.
4. Pass C (only with overlays): the line overlays in the order given, of each first its filled triangles, colour and depth loaded, depth tested or not
   per overlay, never written. Overlay lines are not DS geometry: no lighting, fog, polygon ID or W.
5. Pass D (only with ribbons): the ribbons ([studio/lines.md](studio/lines.md)), which test and write depth among themselves. Before them the translucent pixels of every instance with `DrawInstance::hides_ribbons` write
   their depth, and nothing else: see-through cars. Translucent pixels have no depth before that, so all else is seen through them, and a ribbon behind them would be painted over them. Smoke does not do that: its
   square pictures would cut into the ribbons, and a ribbon behind smoke lies over it.
6. Pictures (`draw_over`, a call of its own): the pictures over the frame, in the order given, without depth.

Not drawn: meshes whose material alpha is 0 (NitroSystem never draws them, §6), shadow polygons (mode 3) of a file, meshes
with both face bits clear, pixels whose final alpha is 0 (texel alpha 0 included).

**Shadow volumes** (`DrawInstance::shadow`; `drawShadowVolume`, §11; formats/cars.md §2.5) take their place among the
translucent draws, in list order. The stencil's 8 bits are: 0-5 the polygon ID + 1 of the last translucent pixel, 6 "the
pixel has polygon ID 2" (written by every opaque pixel, 1 for cars and 0 for all else, so whatever covers a car clears it, and by
every translucent one that comes before the last shadow, by its own ID: a lamp on a car is darkened), 7 the shadow mask. After the
last shadow translucent pixels leave bit 6 alone, because the ribbons take it for what is a car, also behind smoke; and a car's lamps
are drawn once more, without colours, to set it again where no shadow has. Each volume is drawn three times, never writing depth: back faces set bit 7 where the depth test fails;
both faces darken (17/32 of the pixel stays) where the test passes, bit 7 is set and bit 6 is not, and flip both bits, so a
pixel is darkened once, however many faces or other cars' shadows cover it; the last pass clears what is left of bit 7. Over
fogged ground the fog colour × its density is blended instead of black, since the DS fogs the darkened pixel.

## Where the formulas are

`formula.rs` holds a CPU reference of each formula; `shader.wgsl` mirrors them function by function. Unit tests
check the references against hand-worked values from the spec (lighting with and without the shininess table,
modulate/decal bit widths, wrapping, texgen 1 and ENVMAP, fog density, primitive assembly, the game's tables, the
FxColor/132 conversion, presets and material edits). A naga test validates the WGSL without a GPU. The headless test
(`tests/headless.rs`) renders a synthetic model and checks pixels: vertex colour, texture halves, a lit quad (5-bit
15 → 125), back-face culling, translucency (alpha 15 over red → G 123), the depth-equal test passing on a coplanar
decal and failing in mid-air, ENVMAP facing/turned and with `COLOR` after `NORMAL`, fog density on a quad at
W = 4, highlight shading, the normals view and the wireframe; another test triggers an uncaptured GPU error and
checks it is recorded, not panicking. `tests/overlay.rs` renders line overlays: drawn without a model, hidden
behind a quad when depth-tested, drawn over it when not, moved by the per-draw matrix, several per frame; bad
overlays give typed errors. A naga test validates `overlay.wgsl`. `tests/scene.rs` renders scenes: 256
instances of one upload with per-instance colours plus a far quad, the same pixels whatever the list order (one
depth buffer); translucent quads from two instances, and from two meshes of one model, in both orders: with
different polygon IDs the later one is blended over the earlier, with the same ID the first one submitted shows, near or
far; byte-identical frames on one renderer and on a fresh one; the limits (instances,
scene meshes, overlay draws, a material override of the wrong length, a non-finite transform) as typed errors;
a track stand-in (the ground model and a sky box with the race preset: ground colour near, fogged far ground, the
unfogged sky above the horizon and following the camera, the sunk plane under a high camera); and the race lights
following the camera (a wall lit by light 2 from the front, dark from behind after `update`, still lit without
it). `track.rs` unit tests check the ground geometry (extent −320..960, y 0x68 raw, texture coordinates), the
drop, the sky transform and angle wrap. `tests/scene.rs` also checks that the ground really sinks under a high
camera (a tile at y = −1 is hidden by the plane at its low-camera height and shows above the sunk one) and that a
scene's overlays are in world space whatever `Scene::model` holds. They skip with a loud `SKIPPED` message when no GPU adapter exists (e.g. CI
without a GPU); with `TMDS_REQUIRE_GPU=1` a missing adapter fails them instead.

`tests/over.rs` draws a made-up picture over an empty frame in five sizes: every DS pixel has its colour, nothing is seen of what is transparent, and at whole numbers there is no colour in between.

`tests/shadow.rs` renders shadow volumes over a floor: 17/32 inside, nothing outside or for a volume wholly above or below,
once for two that overlap, never on polygon ID 2 whatever the list order, but on what covers it, and on fogged ground at three
densities; before, after and between translucent surfaces of the same and of other polygon IDs, and with a car's own; one model
with several images of different sizes; and a scene whose uniforms do not fit, after which smaller and
equally large ones are drawn again.

GPU tests share one device per test process (`tests/common/mod.rs`, also used by this crate's unit tests and by
tmds-app's tests), which is never
destroyed and used by one test at a time. When each test made and dropped its own in parallel, the test binaries
sometimes hung (8 of 180 runs, and one access violation; NVIDIA driver 32.0.16.1088, Windows 11). The stacks of the
hung processes show a deadlock inside the driver: one of its threads, exiting, waits in the driver's DLL detach, under
Windows' loader lock, while `vkCreateDevice` on another thread loads a DLL. With the shared device: 0 of 480 runs. The
app creates one device and keeps it.

## Deviations from the hardware

Everything below differs from the DS, or is an assumption where the hardware behaviour is not pinned down. The spec
items marked (hw) are the L3 checks against melonDS.

### Geometry and rasterization
1. **Rasterization rules** are the GPU's (top-left fill rule, sub-pixel vertex precision, float interpolation), not
   the DS's (integer screen coordinates, its own edge walking and span rules). Edges and coverage differ by up to a
   pixel.
2. **Quads** are split into two triangles along the v0–v2 diagonal (§3); the DS rasterises quads directly. Non-planar
   or non-convex quads differ.
3. **Interpolation** of colours and texture coordinates is the GPU's perspective-correct float interpolation; the DS
   interpolates with its own precision (and linear colour interpolation along spans is not confirmed).
4. **Clipping**: the GPU clips against its near and far planes. `POLYGON_ATTR` bit 12 (far-plane intersecting) is
   stored but ignored: the DS removes polygons crossing the far plane unless the bit is set; here they are always
   clipped and drawn. (The sky's materials lack the bit, §10.2; at ≈ 1150 units under the camera they stay inside
   the race's 1400 far plane, so this shows only with a viewer camera far above the track.) Bit 13 (1-dot polygons) is ignored: tiny polygons follow GPU coverage.
5. **Polygon/vertex RAM limits** (2048 polygons, 6144 vertices per frame) are not modelled; the DS drops what
   overflows.
6. **Viewport and projection**: any size and aspect; the projection is a standard perspective from `Camera`, not the
   game's `NNS_G3dGlbPerspectiveW` values (the adapter/app chooses the camera).
7. **Facing**: counter-clockwise on screen is front (§13 #1, the recommended default; flip if L3 disagrees).
8. **Billboards** (`BB`): as `NNSi_G3dFuncSbc_BB` (`sbc_tm.c:998-1206`), the current model-view matrix is
   replaced by an identity rotation with its translation and row lengths; the `BB` node's own SRT is not multiplied
   (the SBC's `BB` does not). The renderer applies this to the whole chain including operations that follow the
   `BB`, which equals the game when those are uniform scales (POSSCALE, as in the ROM; the adapter notes anything
   else). The normal matrix becomes identity (normals as given, in view space); the game's mirror flag is ignored.
9. **Matrix precision**: all transforms are f32; the DS uses fx32/fx16 matrices with truncating multiplies.

### Depth
10. **Depth buffer**: a GPU 24-bit perspective Z buffer (with an 8-bit stencil), not the DS's W buffer
    (`GX_BUFFERMODE_W`). Depth resolution and z-fighting differ.
11. **Depth test "equal"** (bit 14): a fragment passes when |W − W_opaque| ≤ W_opaque/512, where W_opaque is the
    view distance written by the opaque pass (pass A) at that pixel. The DS compares its own depth values with a
    small tolerance; the exact tolerance is not modelled, and the test is only against opaque, non-depth-equal
    surfaces (not against other decals or translucent surfaces).
12. **Depth test "less"** for everything else (as the DS's default); translucent pixels write depth only with bit 11.

### Lighting and colour
13. **Lighting arithmetic** is float: N and L are used as given (no 0.9 quantisation of normals or light vectors,
    no fx16 truncation of the light direction), the per-light terms are summed in float and the sum is truncated to
    5 bits once (§5's equation; the DS's truncation points are the open L3 question §13 #6).
14. **Vertex colour without a normal, a `COLOR` or the vertex-colour bit**: white. On the DS it is whatever the engine
    state holds from earlier commands.
15. **Per-pixel vertex colour**: the interpolated vertex colour is rounded to 5 bits per pixel before blending.
16. **Output**: 6-bit colours are written as c₆/63 into an 8-bit `Rgba8Unorm` target (no sRGB encoding). The DS
    outputs 6-bit (18-bit) colour to its LCD.
17. **Toon/highlight** (mode 2): implemented as §8 describes; the toon table index is the vertex colour's red after
    lighting. In highlight mode the vertex colour is modulated as a grey level (its red channel, hw) and the toon
    colour added after. The game uses toon mode with an all-zero table, so toon materials render black (none exist
    in the ROM).

### Texturing
18. **Texture coordinates** are floats in texels; the DS keeps 1.11.4 fixed point (1/16 texel). Texel selection is
    `floor(s)`, nearest texel, no filtering, as the DS.
19. **Texgen** uses float matrices; the ENVMAP matrix is rebuilt per frame from the float vector matrix (the DS reads
    back a fixed-point matrix from the engine). Texgen 2 on a vertex without a normal keeps the plain texcoord.
20. **Texel alpha** goes through RGBA8 (5-bit → 8-bit → `round(a·31/255)`), exact for the usual expansions.

### Translucency and blending
21. **Order of translucent polygons**: submission order (instances, their meshes, each mesh's polygons), as the DS in
    manual sort mode, which the game always uses (`setManualSort(1)`, `src/core/application.cpp:138` and
    `src/core/in_game_mode.cpp:171`; passed every frame, `src/graphics/graphics_manager.cpp:1048`). Every polygon ID in the
    ROM's files is 0, so of two overlapping translucent pixels the first one drawn stays. What differs is **which polygons
    count as translucent**: here each *pixel* is drawn in the opaque or the translucent pass by its own alpha. The DS
    decides by *polygon* and draws translucent ones after all opaque ones (GBATEK, "Rendering Order"), while an opaque
    pixel replaces what is there (GBATEK, "Alpha-Blending"). GBATEK does not say whether a texture with alpha (A3I5, A5I3)
    alone makes a polygon translucent; melonDS treats it so, opaque texels included. Then a half-transparent texel of a
    nearer leaf drawn first is replaced by an opaque texel of a farther leaf drawn later, where this renderer keeps the
    nearer one blended on top. Only pixels at the soft edges of foliage and similar textures differ: tried on tmds-app's 22
    review renders, at most 229 of 576 000 pixels in one (0.04 %). To be compared in an emulator.
22. **Blend equation**: `C = Cs·As/31 + Cd·(1 − As/31)` in the GPU's 8-bit blender; the DS blends 6-bit colours with
    its own fixed-point formula. Over a destination with alpha 0 the DS writes the pixel unblended; here it is
    blended (a translucent pixel over a clear colour with alpha 0 is darkened/tinted by that colour).
23. **Framebuffer alpha**: the larger of source and destination alpha, as the DS. It is the DS framebuffer alpha
    (used by the DS for 2D compositing); the app can ignore it.
24. **Polygon-ID rule**: a translucent pixel is not drawn over a translucent pixel with the same polygon ID,
    implemented with the stencil (ID + 1 per translucent pixel, in 6 bits: IDs 62 and 63, which the game does not use, count
    as one). Of opaque polygon IDs only "is it 2" is stored, for shadows (edge marking, which the game turns off, would use
    them).
25. **Shadow polygons** (mode 3) in a file are not drawn (none in the ROM). The game's shadow volumes, drawn by
    `drawShadowVolume` outside the model data, are (see Frame structure). A shadow never falls on polygon ID 2 only: the DS
    compares with whatever ID the pixel has, which is the same here, because all shadows have ID 2. That is the ID of the last
    polygon drawn there, translucent ones included, as pictures of the running game show (`formats/car-effects.md` 5).

### Fog and global effects
26. **Fog depth**: the fog depth (0-0x7FFF) is W · `Fog::depth_per_unit`, by default 0x7FFF/far (far plane at the
    end of the range); the race preset uses the race camera's far plane (1400 units, `ov002_track_scene.cpp:306`)
    whatever camera the viewer has. How the DS's W-buffer value maps to fog depth is §13 #2's open question; offsets and slopes
    are applied as specified, so absolute fog distances are approximate.
27. **Fog application**: per fragment before blending, using that fragment's own depth and fog bit; the DS fogs the
    final framebuffer pixel with the attributes of the pixel stored there. Fog alpha is not applied (the output
    alpha is used for blending).
28. **Anti-aliasing**: none (the game turns DS edge anti-aliasing on). Edge marking and alpha test are off, as in the
    game.
29. **Clear plane**: never fogged (as the game), no clear bitmap.

### Not in the renderer (adapter or app)
30. The game's culling sphere, visual colour/alpha overrides (fades, the translucent low models) and the paint
    palette (`matt`) are not applied by the renderer; the adapter can bake them into materials.
31. `CALLDL` (none in the ROM): a list is decoded only if it lies inside `MDL0` and is word-aligned; commands in it
    other than vertices and primitives (matrix commands, state) are not applied. And when a `CALLDL` follows a `MAT`
    whose alpha is 0, the game runs the list with the **previous** material's state still in the geometry engine
    (`sbc_tm.c`: the transparent `MAT` sends nothing), while the adapter draws it with the skipped material's
    texture. Not modelled, because no ROM file has a `CALLDL`.
