// tmds-render: DS-style shading (docs/formats/nds-3d.md). Each function mirrors the one of the
// same name in src/formula.rs; keep them in step.
//
// Matrices are uploaded in the DS row-vector convention, row-major; WGSL reads the rows as
// columns, so `m * v` here is `v · M` there and `m[r][c]` indexes the same element.

struct Frame {
    proj: mat4x4<f32>,
    light_dir: array<vec4<f32>, 4>,    // view space
    light_color: array<vec4<f32>, 4>,  // 5-bit
    shininess: array<vec4<f32>, 32>,   // 128 entries, 0-255
    toon: array<vec4<f32>, 32>,        // 5-bit rgb
    fog_table: array<vec4<f32>, 8>,    // 32 entries, 0-127
    fog_color: vec4<f32>,              // 5-bit rgb, alpha
    fog_params: vec4<f32>,             // enabled, offset, step, depth units per view unit
    wire_color: vec4<f32>,             // 0-1
    misc: vec4<u32>,                   // view mode, toon shading (0 toon, 1 highlight)
    view: mat4x4<f32>,                 // for crowds: the others have it in their own matrices
};

struct Draw {
    model_view: mat4x4<f32>,
    normal_view: mat4x4<f32>,
    tex_matrix: mat4x4<f32>,
    diffuse: vec4<f32>,
    ambient: vec4<f32>,
    specular: vec4<f32>,
    emission: vec4<f32>,
    p0: vec4<u32>,   // light mask, flags, polygon mode, polygon alpha
    p1: vec4<u32>,   // texgen, texture width, texture height, wrap bits
    p2: vec4<f32>,   // default S, default T, depth-equal tolerance (relative), -
    tint: vec4<f32>, // colour, and how much of it
};

const FLAG_VTXCOLOR: u32 = 1u;
const FLAG_SHININESS: u32 = 2u;
const FLAG_TEXTURED: u32 = 4u;
const FLAG_DEPTH_EQUAL: u32 = 8u;
const FLAG_FOG: u32 = 16u;
const FLAG_TRANSLUCENT_PASS: u32 = 32u;
const FLAG_ENVMAP: u32 = 64u;  // only in crowds: the texture matrix still wants the normal in view space

const MODE_MODULATE: u32 = 0u;
const MODE_DECAL: u32 = 1u;
const MODE_TOON: u32 = 2u;

const VIEW_SHADED: u32 = 0u;
const VIEW_NORMALS: u32 = 1u;
const VIEW_VERTEX_COLORS: u32 = 2u;
const VIEW_UVS: u32 = 3u;
const VIEW_TEXTURE: u32 = 4u;

@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(1) var opaque_w: texture_2d<f32>;
@group(1) @binding(0) var<uniform> d: Draw;
@group(2) @binding(0) var tex: texture_2d<f32>;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) st: vec2<f32>,
    @location(4) vflags: u32,  // bit 0 lit, bit 1 colour, bit 2 texcoord, bit 3 normal present
};

struct VsOut {
    @builtin(position) @invariant pos: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) st: vec2<f32>,
    @location(2) w: f32,
    @location(3) nview: vec3<f32>,
};

// One of many, all of the same model.
struct VsPlace {
    @location(5) x: vec4<f32>,     // where the model's x axis goes; its place, x
    @location(6) y: vec4<f32>,
    @location(7) z: vec4<f32>,
    @location(8) tint: vec4<f32>,  // colour, and how much of it
};

struct VsOutMany {
    @builtin(position) @invariant pos: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) st: vec2<f32>,
    @location(2) w: f32,
    @location(3) nview: vec3<f32>,
    @location(4) @interpolate(flat) tint: vec4<f32>,
};

struct FsOut {
    @location(0) color: vec4<f32>,
    @location(1) w: f32,
};

// --- lighting (§5) -----------------------------------------------------------------------------

fn shine_lookup(s: f32) -> f32 {
    let i = u32(clamp(floor(s * 128.0), 0.0, 127.0));
    return f.shininess[i / 4u][i % 4u] / 256.0;
}

fn light_levels(l: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let dl = clamp(-dot(l, n), 0.0, 1.0);
    let h = (l + vec3<f32>(0.0, 0.0, -1.0)) * 0.5;
    let hn = max(-dot(h, n), 0.0);
    return vec2<f32>(dl, clamp(hn * hn, 0.0, 1.0));
}

fn light_vertex(n: vec3<f32>) -> vec3<f32> {
    var c = d.emission.xyz;
    let mask = d.p0.x;
    for (var i = 0u; i < 4u; i = i + 1u) {
        if ((mask & (1u << i)) == 0u) {
            continue;
        }
        let lv = light_levels(f.light_dir[i].xyz, n);
        var s = lv.y;
        if ((d.p0.y & FLAG_SHININESS) != 0u) {
            s = shine_lookup(s);
        }
        let lc = f.light_color[i].xyz;
        c = c + (lc * d.specular.xyz * s + lc * d.diffuse.xyz * lv.x + lc * d.ambient.xyz) / 32.0;
    }
    return max(floor(min(c, vec3<f32>(31.0))), vec3<f32>(0.0));
}

// --- texture coordinates (§7.3) ----------------------------------------------------------------

fn texgen(pos: vec3<f32>, normal: vec3<f32>, has_normal: bool, st0: vec2<f32>) -> vec2<f32> {
    let m = d.tex_matrix;
    var st = st0;
    let mode = d.p1.x;
    if (mode == 1u) {
        st = vec2<f32>(
            st0.x * m[0][0] + st0.y * m[1][0] + (m[2][0] + m[3][0]) / 16.0,
            st0.x * m[0][1] + st0.y * m[1][1] + (m[2][1] + m[3][1]) / 16.0,
        );
    } else if (mode == 2u && has_normal) {
        st = (m * vec4<f32>(normal, 0.0)).xy / 16.0 + st0;
    } else if (mode == 3u) {
        st = (m * vec4<f32>(pos, 0.0)).xy / 16.0 + st0;
    }
    return st;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    return vertex(in);
}

@vertex
fn vs_wire(in: VsIn) -> VsOut {
    var out = vertex(in);
    // Pull the edges slightly towards the camera so they win against their own faces.
    out.pos.z = max(out.pos.z - 0.0005 * out.pos.w, 0.0);
    return out;
}

fn many(in: VsIn, p: VsPlace) -> VsOutMany {
    // In a crowd the draw's matrices only go as far as the model.
    let at = (d.model_view * vec4<f32>(in.pos, 1.0)).xyz;
    let n = (d.normal_view * vec4<f32>(in.normal, 0.0)).xyz;
    let world = p.x.xyz * at.x + p.y.xyz * at.y + p.z.xyz * at.z + vec3<f32>(p.x.w, p.y.w, p.z.w);
    let turned = p.x.xyz * n.x + p.y.xyz * n.y + p.z.xyz * n.z;
    let nv = (f.view * vec4<f32>(turned, 0.0)).xyz;
    let is_mirror = (d.p0.y & FLAG_ENVMAP) != 0u;
    let v = lit_vertex(in, f.view * vec4<f32>(world, 1.0), nv, select(in.normal, nv, is_mirror));
    return VsOutMany(v.pos, v.color, v.st, v.w, v.nview, p.tint);
}

@vertex
fn vs_many(in: VsIn, p: VsPlace) -> VsOutMany {
    return many(in, p);
}

@vertex
fn vs_wire_many(in: VsIn, p: VsPlace) -> VsOutMany {
    var out = many(in, p);
    out.pos.z = max(out.pos.z - 0.0005 * out.pos.w, 0.0);
    return out;
}

fn vertex(in: VsIn) -> VsOut {
    let nv = (d.normal_view * vec4<f32>(in.normal, 0.0)).xyz;
    return lit_vertex(in, d.model_view * vec4<f32>(in.pos, 1.0), nv, in.normal);
}

// `pv`, `nv`: the vertex and its normal as the camera sees them. `tn`: the normal that the texture goes by.
fn lit_vertex(in: VsIn, pv: vec4<f32>, nv: vec3<f32>, tn: vec3<f32>) -> VsOut {
    var out: VsOut;
    out.pos = f.proj * pv;
    out.w = -pv.z;
    let has_normal = (in.vflags & 8u) != 0u;
    let lit = (in.vflags & 1u) != 0u;
    out.nview = select(vec3<f32>(0.0), nv, has_normal);

    var vc: vec3<f32>;
    if (lit) {
        vc = light_vertex(nv);
    } else if ((in.vflags & 2u) != 0u) {
        vc = in.color;
    } else if ((d.p0.y & FLAG_VTXCOLOR) != 0u) {
        vc = d.diffuse.xyz;
    } else {
        vc = vec3<f32>(31.0);
    }
    if (d.p0.z == MODE_TOON && f.misc.y == 0u) {
        vc = f.toon[u32(clamp(vc.r, 0.0, 31.0))].xyz;
    }
    out.color = vc;

    let st0 = select(d.p2.xy, in.st, (in.vflags & 4u) != 0u);
    out.st = texgen(in.pos, tn, has_normal, st0);
    return out;
}

// --- texturing and blending (§7.2, §7.4) -------------------------------------------------------

fn wrap_texel(i: i32, size: i32, repeat: bool, flip: bool) -> i32 {
    let n = max(size, 1);
    if (!repeat) {
        return clamp(i, 0, n - 1);
    }
    if (flip) {
        let p = 2 * n;
        let m = ((i % p) + p) % p;
        return select(m, p - 1 - m, m >= n);
    }
    return ((i % n) + n) % n;
}

fn sample_texel(st: vec2<f32>) -> vec4<f32> {
    let w = i32(d.p1.y);
    let h = i32(d.p1.z);
    let wrap = d.p1.w;
    let x = wrap_texel(i32(floor(st.x)), w, (wrap & 1u) != 0u, (wrap & 4u) != 0u);
    let y = wrap_texel(i32(floor(st.y)), h, (wrap & 2u) != 0u, (wrap & 8u) != 0u);
    // 5-bit values, alpha 0-31.
    return round(textureLoad(tex, vec2<i32>(x, y), 0) * 31.0);
}

fn expand6(c: vec3<f32>) -> vec3<f32> {
    return select(vec3<f32>(0.0), 2.0 * c + 1.0, c > vec3<f32>(0.0));
}

// Returns 6-bit RGB and 5-bit alpha.
fn combine(mode: u32, textured: bool, t: vec4<f32>, v5: vec3<f32>, av: f32) -> vec4<f32> {
    let v6 = expand6(v5);
    if (!textured) {
        return vec4<f32>(v6, av);
    }
    let t6 = expand6(t.rgb);
    let ta = t.a;
    if (mode == MODE_DECAL) {
        var c: vec3<f32>;
        if (ta <= 0.0) {
            c = v6;
        } else if (ta >= 31.0) {
            c = t6;
        } else {
            c = floor((t6 * ta + v6 * (31.0 - ta)) / 32.0);
        }
        return vec4<f32>(c, av);
    }
    // Modulate (and toon, which modulates the replaced vertex colour).
    let c = floor(((t6 + 1.0) * (v6 + 1.0) - 1.0) / 64.0);
    let a = floor(((ta + 1.0) * (av + 1.0) - 1.0) / 32.0);
    return vec4<f32>(c, a);
}

// --- fog (§9) ----------------------------------------------------------------------------------

fn fog_entry(i: u32) -> f32 {
    let j = min(i, 31u);
    let v = f.fog_table[j / 4u][j % 4u];
    return select(v, 128.0, v >= 127.0);
}

fn fog_density(depth: f32) -> f32 {
    let x = (depth - f.fog_params.y) / f.fog_params.z;
    if (x <= 0.0) {
        return fog_entry(0u);
    }
    let i = floor(x);
    if (i >= 31.0) {
        return fog_entry(31u);
    }
    let iu = u32(i);
    return fog_entry(iu) + (fog_entry(iu + 1u) - fog_entry(iu)) * (x - i);
}

fn apply_fog(c6: vec3<f32>, w: f32) -> vec3<f32> {
    let dens = fog_density(clamp(w * f.fog_params.w, 0.0, 32767.0));
    let fog6 = expand6(f.fog_color.xyz);
    return (fog6 * dens + c6 * (128.0 - dens)) / 128.0;
}

// --- fragment ----------------------------------------------------------------------------------

fn debug_color(in: VsOut, textured: bool) -> vec3<f32> {
    let view = f.misc.x;
    var c = vec3<f32>(1.0);
    if (view == VIEW_NORMALS) {
        c = vec3<f32>(0.5);
        if (dot(in.nview, in.nview) > 0.0) {
            c = normalize(in.nview) * 0.5 + 0.5;
        }
    } else if (view == VIEW_VERTEX_COLORS) {
        c = round(in.color) / 31.0;
    } else if (view == VIEW_UVS) {
        c = vec3<f32>(0.0, 0.0, 0.5);
        if (textured) {
            let size = vec2<f32>(f32(d.p1.y), f32(d.p1.z));
            c = vec3<f32>(fract(in.st / size), 0.0);
        }
    } else if (textured) {
        c = sample_texel(in.st).rgb / 31.0;
    }
    return c;
}

@fragment
fn fs_main(in: VsOut) -> FsOut {
    return pixel(in, d.tint);
}

@fragment
fn fs_many(in: VsOutMany) -> FsOut {
    return pixel(VsOut(in.pos, in.color, in.st, in.w, in.nview), in.tint);
}

// A tint keeps light and shade, but a dark paint does not make it dark: it is there to be seen from afar.
fn tinted(c6: vec3<f32>, tint: vec4<f32>) -> vec3<f32> {
    let bright = dot(c6, vec3<f32>(0.299, 0.587, 0.114)) / 63.0;
    return mix(c6, tint.rgb * 63.0 * min(0.6 + 0.8 * bright, 1.0), tint.a);
}

fn pixel(in: VsOut, tint: vec4<f32>) -> FsOut {
    var out: FsOut;
    out.w = in.w;
    let flags = d.p0.y;
    let textured = (flags & FLAG_TEXTURED) != 0u;

    // Depth test "equal" (§6), with a tolerance, against the opaque pass's W.
    if ((flags & FLAG_DEPTH_EQUAL) != 0u) {
        let wo = textureLoad(opaque_w, vec2<i32>(floor(in.pos.xy)), 0).r;
        if (abs(in.w - wo) > d.p2.z * max(abs(wo), 1e-6)) {
            discard;
        }
    }

    if (f.misc.x != VIEW_SHADED) {
        if (f.misc.x == VIEW_TEXTURE && textured && sample_texel(in.st).a == 0.0) {
            discard;
        }
        out.color = vec4<f32>(debug_color(in, textured), 1.0);
        return out;
    }

    var t = vec4<f32>(31.0);
    if (textured) {
        t = sample_texel(in.st);
    }
    let v5 = clamp(round(in.color), vec3<f32>(0.0), vec3<f32>(31.0));
    let highlight = d.p0.z == MODE_TOON && f.misc.y == 1u;
    // Highlight modulates with the vertex red as a grey level (formula::highlight_vertex, hw).
    let vm = select(v5, vec3<f32>(v5.r), highlight);
    var px = combine(d.p0.z, textured, t, vm, f32(d.p0.w));
    if (highlight) {
        // The toon colour (indexed by the vertex red) is added after blending.
        let add = expand6(f.toon[u32(v5.r)].xyz);
        px = vec4<f32>(min(px.rgb + add, vec3<f32>(63.0)), px.a);
    }

    let a = px.a;
    if (a <= 0.0) {
        discard;
    }
    let translucent_pass = (flags & FLAG_TRANSLUCENT_PASS) != 0u;
    if (translucent_pass == (a >= 31.0)) {
        discard;
    }
    var c6 = px.rgb;
    if (tint.a > 0.0) {
        c6 = tinted(c6, tint);
    }
    if (f.fog_params.x != 0.0 && (flags & FLAG_FOG) != 0u) {
        c6 = apply_fog(c6, in.w);
    }
    out.color = vec4<f32>(c6 / 63.0, a / 31.0);
    return out;
}

// A shadow volume's faces (drawShadowVolume, 11): black at alpha 14, i.e. 17/32 of the pixel stays. The surface behind
// is already fogged, while the DS fogs the darkened pixel; blending the fog's own share instead of black gives the same.
@fragment
fn fs_shadow(in: VsOut) -> FsOut {
    var out: FsOut;
    out.w = in.w;
    var c6 = vec3<f32>(0.0);
    if (f.fog_params.x != 0.0 && (d.p0.y & FLAG_FOG) != 0u) {
        let ground = textureLoad(opaque_w, vec2<i32>(floor(in.pos.xy)), 0).r;
        let dens = fog_density(clamp(ground * f.fog_params.w, 0.0, 32767.0));
        c6 = expand6(f.fog_color.xyz) * dens / 128.0;
    }
    out.color = vec4<f32>(c6 / 63.0, 15.0 / 32.0);
    return out;
}

@fragment
fn fs_wire(in: VsOut) -> FsOut {
    var out: FsOut;
    out.w = in.w;
    out.color = f.wire_color;
    return out;
}
