// tmds-render line overlays: unlit coloured line segments (grid cells, trigger boxes, collision edges) drawn after
// the model in their own pass. Matrices are row-major in Rust (row-vector convention); WGSL reads the rows as
// columns, so `m * v` here is `v · M` there (see math.rs).

struct OverlayDraw {
    mvp: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> u: OverlayDraw;

struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(v: LineIn) -> LineOut {
    var out: LineOut;
    out.clip = u.mvp * vec4<f32>(v.pos, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_line(v: LineOut) -> @location(0) vec4<f32> {
    return v.color;
}
