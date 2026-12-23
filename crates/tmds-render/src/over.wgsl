// tmds-render pictures over the frame: the game's 2D pictures and texts, in the DS's pixels, however large the frame is.
//
// A pixel of the picture stays a square with sharp sides. Only the frame's pixels that lie on such a side get a colour in between, so that all
// squares look equally large also where a DS pixel is not a whole number of the frame's pixels.

@group(0) @binding(0) var picture: texture_2d<f32>;

struct OverIn {
    @location(0) pos: vec2<f32>,
    // In the picture's pixels.
    @location(1) at: vec2<f32>,
    // The part that is drawn: left, top, right, bottom. Outside of it nothing is there.
    @location(2) part: vec4<f32>,
    // The frame's pixels for one of the picture.
    @location(3) scale: f32,
};

struct OverOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,
    @location(1) @interpolate(flat) part: vec4<f32>,
    @location(2) @interpolate(flat) scale: f32,
};

@vertex
fn vs_over(v: OverIn) -> OverOut {
    var out: OverOut;
    out.clip = vec4<f32>(v.pos, 0.0, 1.0);
    out.at = v.at;
    out.part = v.part;
    out.scale = v.scale;
    return out;
}

// Multiplied with its alpha, so that a transparent pixel's colour does not count.
fn pixel(at: vec2<f32>, part: vec4<f32>) -> vec4<f32> {
    if any(at < part.xy) || any(at >= part.zw) {
        return vec4<f32>(0.0);
    }
    let c = textureLoad(picture, vec2<i32>(at), 0);
    return vec4<f32>(c.rgb * c.a, c.a);
}

@fragment
fn fs_over(v: OverOut) -> @location(0) vec4<f32> {
    let p = v.at - 0.5;
    let first = floor(p);
    // How much of this pixel of the frame lies on the next pixel of the picture.
    let t = clamp((p - first - 0.5) * max(v.scale, 1.0) + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    let above = mix(pixel(first, v.part), pixel(first + vec2<f32>(1.0, 0.0), v.part), t.x);
    let below = mix(pixel(first + vec2<f32>(0.0, 1.0), v.part), pixel(first + vec2<f32>(1.0, 1.0), v.part), t.x);
    return mix(above, below, t.y);
}
