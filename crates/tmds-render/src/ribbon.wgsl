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
    // Never thinner than this on the screen: half of it, in pixels. Where it fades that gets less, too, down to a hair line.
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
    // Not 0: it gets thinner and fainter towards the first step that is shown. 1 / the steps that are shown.
    fade: f32,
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

// A place on the line.
struct Place {
    p: vec3<f32>,
    up: vec4<f32>,
    // Counted from the clock.
    step: f32,
    value: f32,
};

fn between(a: Place, b: Place, t: f32) -> Place {
    return Place(mix(a.p, b.p, t), mix(a.up, b.up, t), mix(a.step, b.step, t), mix(a.value, b.value, t));
}

// How much is left at a step of what fades: 0 at the first one that is shown, 1 at the last.
fn left_at(step: f32) -> f32 {
    return select(1.0, clamp((step - look.first_step) * look.fade, 0.0, 1.0), look.fade > 0.0);
}

// One end of a stretch that goes `along`. `other`: the way of the stretch it meets there, if it meets one. Both of them get the same edge:
// nothing here depends on which of the two asks.
fn end_at(at: Place, along: vec3<f32>, other: vec3<f32>, meets: bool) -> End {
    let p = at.p;
    let left = left_at(at.step);
    let half_width = look.half_width * left;
    let ray = direction(p - frame.eye, vec3<f32>(0.0, 0.0, 1.0));
    var facing = ray;
    if look.on_screen == 0.0 {
        facing = direction((look.model * vec4<f32>(at.up.xyz, 0.0)).xyz, vec3<f32>(0.0, 1.0, 0.0));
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
    let least = max(look.least * left, min(look.least, 0.5)) * pixel;
    if look.on_screen != 0.0 {
        out.half_width = max(half_width * pixel, least);
    } else {
        out.half_width = max(half_width, least);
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
    var a = Place(world(v.a, v.a_up), v.a_up, v.a.w - frame.clock, v.a_value);
    var b = Place(world(v.b, v.b_up), v.b_up, v.b.w - frame.clock, v.b_value);
    if v.b_up.w < 0.5 || b.step < look.first_step || a.step > look.last_step || all(v.a.xyz == v.b.xyz) {
        // Nothing is driven here, or it is not shown: outside of what is drawn, all four at one place.
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let along = direction(b.p - a.p, vec3<f32>(0.0, 0.0, 1.0));
    let come = direction(a.p - world(v.before, v.before_up), along);
    let go = direction(world(v.after, v.after_up) - b.p, along);
    var cut_a = false;
    var cut_b = false;
    if look.fade > 0.0 {
        // It is as thin as it should be only if it ends exactly where the steps do, and not at the next point.
        let whole_a = a;
        let whole_b = b;
        let steps = max(b.step - a.step, 1.0e-6);
        // Also at the very step, or it would have a round end there and a straight one in the next moment.
        cut_a = a.step <= look.first_step;
        cut_b = b.step >= look.last_step;
        if cut_a {
            a = between(whole_a, whole_b, (look.first_step - whole_a.step) / steps);
        }
        if cut_b {
            b = between(whole_a, whole_b, (look.last_step - whole_a.step) / steps);
        }
    }
    // A width on the screen has no meaning behind the camera. So what cannot be seen is cut off first, with its step and its value.
    let a_far = dot(a.p - frame.eye, frame.forward) - frame.near;
    let b_far = dot(b.p - frame.eye, frame.forward) - frame.near;
    if a_far <= 0.0 && b_far <= 0.0 {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let near = between(a, b, a_far / (a_far - b_far));
    if a_far < 0.0 {
        a = near;
        cut_a = true;
    }
    if b_far < 0.0 {
        b = near;
        cut_b = true;
    }
    let long = length(b.p - a.p);
    var start = end_at(a, along, come, v.a_up.w > 0.5 && !cut_a);
    var stop = end_at(b, along, go, v.after_up.w > 0.5 && !cut_b);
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
        p = a.p - along * a_cap + start.offset * across;
        out.outside = vec2<f32>(a_cap / a_unit, -(long + a_cap) / b_unit);
        out.at_step = a.step;
        out.value = a.value;
    } else {
        p = b.p + along * b_cap + stop.offset * across;
        out.outside = vec2<f32>(-(long + b_cap) / a_unit, b_cap / b_unit);
        out.at_step = b.step;
        out.value = b.value;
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

fn opacity_at(v: Ribbon) -> f32 {
    let gone = 1.0 - left_at(v.at_step);
    return look.opacity * (1.0 - gone * gone);
}

@fragment
fn fs_ribbon(v: Ribbon) -> @location(0) vec4<f32> {
    return vec4<f32>(painted(v), opacity_at(v));
}

// The part that is behind something.
@fragment
fn fs_hidden(v: Ribbon) -> @location(0) vec4<f32> {
    return vec4<f32>(painted(v), opacity_at(v) * look.hidden);
}
