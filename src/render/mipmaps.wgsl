@group(0) @binding(0) var image: texture_2d<f32>;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4(corner * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
}

@fragment fn fragment(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let size = textureDimensions(image);
    let ratio = vec2<f32>(size) / vec2<f32>(max(size / 2u, vec2(1u)));
    let start = floor(pixel.xy) * ratio;
    let end = min(start + ratio, vec2<f32>(size));
    var sum = vec4(0.0);
    for (var y = i32(floor(start.y)); y < i32(ceil(end.y)); y++) {
        for (var x = i32(floor(start.x)); x < i32(ceil(end.x)); x++) {
            let texel = vec2(x, y);
            let overlap = min(end, vec2<f32>(texel) + 1.0) - max(start, vec2<f32>(texel));
            sum += textureLoad(image, texel, 0) * overlap.x * overlap.y;
        }
    }
    return sum / (ratio.x * ratio.y);
}
