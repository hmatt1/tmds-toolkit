// tmds-render ribbons: lines with a thickness (ribbon.rs). Each stretch between two points is one instance of four corners. At a point where the
// line goes on nearly straight, both stretches end on the same edge, so there is neither a gap nor an overlap; where it turns sharply, and
// at its ends, each has a round cap, so there is no spike either. Matrices as in overlay.wgsl.

struct Frame {
    view_proj: mat4x4<f32>,
    eye: vec3<f32>,
    // The step that the picture shows.
    clock: f32,
    // Where the camera looks, and from which distance on it sees.
    forward: vec3<f32>,
    near: f32,
    // What one pixel covers at a distance of 1 from the camera (u).
    pixel: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
};

struct Look {
    model: mat4x4<f32>,
    // In pixels if `on_screen` is not 0, else in u.
    half_width: f32,
    on_screen: f32,
    // Never thinner than this on the screen: half of it, in pixels.
    least: f32,
    // Moved this far along the way up (u).
    lift: f32,
    // The steps that are shown, counted from the clock.
    first_step: f32,
    last_step: f32,
    opacity: f32,
    // What is left of the opacity behind something.
    hidden: f32,
    // The value at the first colour, and 1 / the way to the last one's.
    low: f32,
    per_value: f32,
    // It is seen though something is in front of it by less than this (u).
    near_by: f32,
    pad0: f32,
    // 64 colours, RGBA8.
    colors: array<vec4<u32>, 16>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> look: Look;

// A place and its step; its way up, and whether the line comes there from the point before.
struct Corner {
    @location(0) before: vec4<f32>,
    @location(1) before_up: vec4<f32>,
    @location(2) a: vec4<f32>,
    @location(3) a_up: vec4<f32>,
    @location(4) b: vec4<f32>,
    @location(5) b_up: vec4<f32>,
    @location(6) after: vec4<f32>,
    @location(7) after_up: vec4<f32>,
    @location(8) a_value: f32,
    @location(9) b_value: f32,
};

struct Ribbon {
    @invariant @builtin(position) clip: vec4<f32>,
    // Across the line, -1 to 1; how far before its beginning, and after its end, in half widths (below 0: not outside).
    @location(0) across: f32,
    @location(1) outside: vec2<f32>,
    // Counted from the clock.
    @location(2) at_step: f32,
    @location(3) value: f32,
};

fn world(p: vec4<f32>, up: vec4<f32>) -> vec3<f32> {
    return (look.model * vec4<f32>(p.xyz + up.xyz * look.lift, 1.0)).xyz;
}

fn direction(v: vec3<f32>, other: vec3<f32>) -> vec3<f32> {
    let l = length(v);
    if l > 1.0e-6 {
        return v / l;
    }
    return other;
}

// The way across a line that goes `along`, seen from where `facing` comes from. Any, if it goes straight there.
fn side(along: vec3<f32>, facing: vec3<f32>) -> vec3<f32> {
    let c = cross(along, facing);
    let l = length(c);
    if l > 1.0e-4 {
        return c / l;
    }
    let other = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(facing.y) < 0.9);
    return normalize(cross(other, facing));
}

struct End {
    // From the middle to the edge.
    offset: vec3<f32>,
    half_width: f32,
    is_round: bool,
    // Seen from its edge, a flat ribbon is turned to the camera, or it would be thinner than a pixel.
    is_turned: bool,
    // Which way across the offset goes on the screen.
    way: f32,
};

// One end of a stretch that goes `along`. `other`: the way of the stretch it meets there, if it meets one. Both of them get the same edge:
// nothing here depends on which of the two asks.
fn end_at(p: vec3<f32>, up: vec4<f32>, along: vec3<f32>, other: vec3<f32>, meets: bool) -> End {
    let ray = direction(p - frame.eye, vec3<f32>(0.0, 0.0, 1.0));
    var facing = ray;
    if look.on_screen == 0.0 {
        facing = direction((look.model * vec4<f32>(up.xyz, 0.0)).xyz, vec3<f32>(0.0, 1.0, 0.0));
    }
    let own = side(along, facing);
    var out: End;
    out.is_round = true;
    out.offset = own;
    var middle = along;
    if meets {
        let theirs = side(other, facing);
        let turn = dot(own, theirs);
        // Up to 45 degrees.
        if turn > 0.7 {
            out.offset = (own + theirs) / (1.0 + turn);
            out.is_round = false;
            middle = direction(along + other, along);
        }
    }
    let across = side(middle, ray);
    let pixel = max(dot(p - frame.eye, frame.forward), 0.0) * frame.pixel;
    let least = look.least * pixel;
    if look.on_screen != 0.0 {
        out.half_width = max(look.half_width * pixel, least);
    } else {
        out.half_width = max(look.half_width, least);
    }
    out.offset *= out.half_width;
    let seen = dot(out.offset, across);
    out.way = select(1.0, -1.0, seen < 0.0);
    out.is_turned = abs(seen) < least;
    if out.is_turned {
        out.offset = across * least * out.way;
    }
    return out;
}

@vertex
fn vs_ribbon(v: Corner, @builtin(vertex_index) corner: u32) -> Ribbon {
    var out: Ribbon;
    var a_step = v.a.w - frame.clock;
    var b_step = v.b.w - frame.clock;
    if v.b_up.w < 0.5 || b_step < look.first_step || a_step > look.last_step {
        // Nothing is driven here, or it is not shown: outside of what is drawn, all four at one place.
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    var a = world(v.a, v.a_up);
    var b = world(v.b, v.b_up);
    let along = direction(b - a, vec3<f32>(0.0, 0.0, 1.0));
    let come = direction(a - world(v.before, v.before_up), along);
    let go = direction(world(v.after, v.after_up) - b, along);
    // A width on the screen has no meaning behind the camera. So what cannot be seen is cut off first, with its step and its value.
    var a_up = v.a_up;
    var b_up = v.b_up;
    var a_value = v.a_value;
    var b_value = v.b_value;
    let a_far = dot(a - frame.eye, frame.forward) - frame.near;
    let b_far = dot(b - frame.eye, frame.forward) - frame.near;
    if a_far <= 0.0 && b_far <= 0.0 {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let cut = a_far / (a_far - b_far);
    let cut_a = a_far < 0.0;
    let cut_b = b_far < 0.0;
    if cut_a || cut_b {
        let p = mix(a, b, cut);
        let up = mix(a_up, b_up, cut);
        let step = mix(a_step, b_step, cut);
        let value = mix(a_value, b_value, cut);
        if cut_a {
            a = p;
            a_up = up;
            a_step = step;
            a_value = value;
        } else {
            b = p;
            b_up = up;
            b_step = step;
            b_value = value;
        }
    }
    let long = length(b - a);
    var start = end_at(a, a_up, along, come, v.a_up.w > 0.5 && !cut_a);
    var stop = end_at(b, b_up, along, go, v.after_up.w > 0.5 && !cut_b);
    start.is_round = start.is_round && !cut_a;
    stop.is_round = stop.is_round && !cut_b;
    if (start.is_turned || stop.is_turned) && start.way != stop.way {
        // Or its two edges would cross in the middle.
        stop.offset = -stop.offset;
    }
    let a_cap = select(0.0, start.half_width, start.is_round);
    let b_cap = select(0.0, stop.half_width, stop.is_round);
    let a_unit = max(start.half_width, 1.0e-6);
    let b_unit = max(stop.half_width, 1.0e-6);
    let across = select(-1.0, 1.0, (corner & 1u) == 1u);
    var p: vec3<f32>;
    if corner < 2u {
        p = a - along * a_cap + start.offset * across;
        out.outside = vec2<f32>(a_cap / a_unit, -(long + a_cap) / b_unit);
        out.at_step = a_step;
        out.value = a_value;
    } else {
        p = b + along * b_cap + stop.offset * across;
        out.outside = vec2<f32>(-(long + b_cap) / a_unit, b_cap / b_unit);
        out.at_step = b_step;
        out.value = b_value;
    }
    out.clip = frame.view_proj * vec4<f32>(p, 1.0);
    let ray = p - frame.eye;
    let far = length(ray);
    if look.near_by > 0.0 && far > 2.0 * look.near_by {
        // The depth of a place that is so much nearer, on the same pixel.
        let nearer = frame.view_proj * vec4<f32>(p - ray / far * look.near_by, 1.0);
        if nearer.w > 0.0 && nearer.z > 0.0 {
            out.clip.z = nearer.z / nearer.w * out.clip.w;
        }
    }
    out.across = across;
    return out;
}

// All of the picture, to take the ribbons' numbers out of the stencil.
@vertex
fn vs_wipe(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i & 1u) * 4.0 - 1.0;
    let y = f32(i >> 1u) * 4.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_wipe() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

fn color_at(i: u32) -> vec3<f32> {
    return unpack4x8unorm(look.colors[i / 4u][i % 4u]).rgb;
}

fn painted(v: Ribbon) -> vec3<f32> {
    let cap = max(v.outside.x, v.outside.y);
    if cap > 0.0 && cap * cap + v.across * v.across > 1.0 {
        discard;
    }
    if v.at_step < look.first_step || v.at_step > look.last_step {
        discard;
    }
    let at = clamp((v.value - look.low) * look.per_value, 0.0, 1.0) * 63.0;
    let i = u32(at);
    return mix(color_at(i), color_at(min(i + 1u, 63u)), fract(at));
}

@fragment
fn fs_ribbon(v: Ribbon) -> @location(0) vec4<f32> {
    return vec4<f32>(painted(v), look.opacity);
}

// The part that is behind something.
@fragment
fn fs_hidden(v: Ribbon) -> @location(0) vec4<f32> {
    return vec4<f32>(painted(v), look.opacity * look.hidden);
}
