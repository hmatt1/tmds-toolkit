// tmds-render strands (strands.rs): between two points that follow each other a stretch of four corners, of the same width on the screen wherever it is.
// Matrices as in overlay.wgsl.

struct Look {
    view_proj: mat4x4<f32>,
    // Of the picture, in pixels.
    size: vec2<f32>,
    half_width: f32,
    opacity: f32,
    // The steps that are shown.
    first: f32,
    last: f32,
    // Not 0: fainter towards the first one. 1 / the steps that are shown.
    fade: f32,
    near: f32,
};

@group(0) @binding(0) var<uniform> look: Look;

struct Stretch {
    // A place and its step.
    @location(0) a: vec4<f32>,
    @location(1) b: vec4<f32>,
    @location(2) color: vec4<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(linear) step: f32,
    @location(1) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_strand(v: Stretch, @builtin(vertex_index) corner: u32) -> Out {
    var out: Out;
    out.color = v.color;
    // Outside of what is drawn, all four at one place.
    out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    if v.b.w <= v.a.w || v.b.w < look.first || v.a.w > look.last {
        return out;
    }
    var a = look.view_proj * vec4<f32>(v.a.xyz, 1.0);
    var b = look.view_proj * vec4<f32>(v.b.xyz, 1.0);
    var a_step = v.a.w;
    var b_step = v.b.w;
    if a.w < look.near && b.w < look.near {
        return out;
    }
    // A width on the screen has no meaning behind the camera.
    if a.w < look.near {
        let t = (look.near - a.w) / (b.w - a.w);
        a = mix(a, b, t);
        a_step = mix(a_step, b_step, t);
    } else if b.w < look.near {
        let t = (look.near - b.w) / (a.w - b.w);
        b = mix(b, a, t);
        b_step = mix(b_step, a_step, t);
    }
    let along = (b.xy / b.w - a.xy / a.w) * look.size;
    let long = length(along);
    let way = select(vec2<f32>(1.0, 0.0), along / long, long > 1.0e-4);
    let side = select(-1.0, 1.0, (corner & 1u) == 1u);
    // The picture is 2 wide and 2 high here.
    let offset = vec2<f32>(-way.y, way.x) * side * look.half_width * 2.0 / look.size;
    let is_start = corner < 2u;
    let p = select(b, a, is_start);
    out.clip = vec4<f32>(p.xy + offset * p.w, p.z, p.w);
    out.step = select(b_step, a_step, is_start);
    return out;
}

@fragment
fn fs_strand(v: Out) -> @location(0) vec4<f32> {
    if v.step < look.first || v.step > look.last {
        discard;
    }
    let left = select(1.0, clamp((v.step - look.first) * look.fade, 0.0, 1.0), look.fade > 0.0);
    return vec4<f32>(v.color.rgb, v.color.a * look.opacity * left);
}
