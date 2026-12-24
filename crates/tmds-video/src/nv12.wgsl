// colour.rs on the GPU: the same whole numbers, so the same bytes.

@group(0) @binding(0) var picture: texture_2d<f32>;
// Four bytes of the result in each.
@group(0) @binding(1) var<storage, read_write> result: array<u32>;

fn pixel(x: u32, y: u32) -> vec3<i32> {
    return vec3<i32>(round(textureLoad(picture, vec2<u32>(x, y), 0).rgb * 255.0));
}

fn dot3(a: vec3<i32>, b: vec3<i32>) -> i32 {
    return a.x * b.x + a.y * b.y + a.z * b.z;
}

fn brightness(x: u32, y: u32) -> u32 {
    let c = pixel(x, y);
    return u32((dot3(vec3<i32>(11966, 40254, 4064), c) + (16 << 16u) + (1 << 15u)) >> 16u);
}

// Both rows of a column.
fn sum(x: u32, y: u32) -> vec3<i32> {
    return pixel(x, y) + pixel(x, y + 1u);
}

// `x` is a byte of the row: the even ones are blue's, the odd ones red's.
fn colour(x: u32, y: u32) -> u32 {
    let column = x & 0xfffffffeu;
    let left = max(column, 1u) - 1u;
    let c = sum(left, y) + 2 * sum(column, y) + sum(column + 1u, y);
    let f = select(vec3<i32>(28785, -26145, -2640), vec3<i32>(-6596, -22189, 28785), x == column);
    return u32((dot3(f, c) + (128 << 19u) + (1 << 18u)) >> 19u);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(picture);
    let all = size.x * size.y;
    if id.x >= arrayLength(&result) {
        return;
    }
    var word = 0u;
    for (var i = 0u; i < 4u; i++) {
        let at = id.x * 4u + i;
        var byte = 0u;
        if at < all {
            byte = brightness(at % size.x, at / size.x);
        } else if at < all / 2u * 3u {
            let c = at - all;
            byte = colour(c % size.x, c / size.x * 2u);
        }
        word |= byte << (8u * i);
    }
    result[id.x] = word;
}
