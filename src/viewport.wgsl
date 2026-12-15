struct Frame {
    view_projection: mat4x4<f32>,
    inverse_projection: mat4x4<f32>,
    eye: vec4<f32>,
    grid: vec4<f32>,
    flags: vec4<f32>,
    backdrop_center: vec4<f32>,
    backdrop_edge: vec4<f32>,
    grid_color: vec4<f32>,
    wire_color: vec4<f32>,
}

struct Object {
    world: mat4x4<f32>,
    normal: mat4x4<f32>,
    facing: vec4<f32>,
}

struct Material {
    color: vec4<f32>,
    emissive: vec4<f32>,
    surface: vec4<f32>,
    flags: vec4<f32>,
    sidedness: vec4<f32>,
    uv_scale_offset: array<vec4<f32>, 5>,
    uv_rotation_set: array<vec4<f32>, 5>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> object: Object;
@group(1) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;
@group(2) @binding(0) var<uniform> material: Material;
@group(2) @binding(1) var base_map: texture_2d<f32>;
@group(2) @binding(2) var mr_map: texture_2d<f32>;
@group(2) @binding(3) var normal_map: texture_2d<f32>;
@group(2) @binding(4) var ao_map: texture_2d<f32>;
@group(2) @binding(5) var emissive_map: texture_2d<f32>;
@group(2) @binding(6) var base_sampler: sampler;
@group(2) @binding(7) var mr_sampler: sampler;
@group(2) @binding(8) var normal_sampler: sampler;
@group(2) @binding(9) var ao_sampler: sampler;
@group(2) @binding(10) var emissive_sampler: sampler;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(x / 12.92, pow((x + 0.055) / 1.055, vec3(2.4)), x > vec3(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(x * 12.92, 1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, x > vec3(0.0031308));
}

fn surface_out(c: vec3<f32>) -> vec3<f32> {
    return select(linear_to_srgb(c), c, frame.flags.y > 0.5);
}

struct Backdrop {
    @builtin(position) clip: vec4<f32>,
    @location(0) plane: vec2<f32>,
}

@vertex fn background_vertex(@builtin(vertex_index) i: u32) -> Backdrop {
    let p = vec2(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return Backdrop(vec4(p, 0.99999, 1.0), p);
}

fn grid_coverage(p: vec2<f32>) -> f32 {
    let derivative = max(fwidth(p), vec2(0.0001));
    let gridline = abs(fract(p + 0.5) - 0.5) / derivative;
    let value = 1.0 - clamp(min(gridline.x, gridline.y), 0.0, 1.0);
    return value * (1.0 - smoothstep(0.22, 0.7, max(derivative.x, derivative.y)));
}

@fragment fn background_fragment(input: Backdrop) -> @location(0) vec4<f32> {
    let vignette = clamp(length(input.plane * vec2(0.65, 0.8) - vec2(0.0, 0.16)), 0.0, 1.0);
    var color = mix(frame.backdrop_center.rgb, frame.backdrop_edge.rgb, vignette);
    if frame.flags.x > 0.5 {
        let h0 = frame.inverse_projection * vec4(input.plane, 0.0, 1.0);
        let h1 = frame.inverse_projection * vec4(input.plane, 0.99, 1.0);
        let origin = h0.xyz / h0.w;
        let ray = h1.xyz / h1.w - origin;
        let denominator = select(ray.y, 1e-8, abs(ray.y) < 1e-8);
        let t = (frame.grid.x - origin.y) / denominator;
        let point = origin + ray * t;
        let grid_pos = (point.xz - frame.grid.zw) / frame.grid.y;
        let minor = grid_coverage(grid_pos);
        let major = grid_coverage(grid_pos / 5.0);
        let fade = 1.0 - smoothstep(1.1, 5.0, distance(point, frame.eye.xyz) / frame.flags.z);
        if t > 0.0 {
            color = mix(color, frame.grid_color.rgb, max(minor * 0.092, major * 0.195) * fade);
        }
    }
    return vec4(select(color, srgb_to_linear(color), frame.flags.y > 0.5), 1.0);
}

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv2: vec2<f32>,
    @location(4) joints: vec4<u32>,
    @location(5) weights: vec4<f32>,
    @location(6) color: vec4<f32>,
}

struct Surface {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv2: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) @interpolate(flat) winding: u32,
}

fn model_surface(input: Vertex) -> Surface {
    var world = object.world;
    var normal = (object.normal * vec4(input.normal, 0.0)).xyz;
    let mesh_mirrored = object.facing.x > 0.5;
    var winding = 0u;
    let weight = dot(input.weights, vec4(1.0));
    if weight > 0.0001 {
        world = (bones[input.joints.x] * input.weights.x
            + bones[input.joints.y] * input.weights.y
            + bones[input.joints.z] * input.weights.z
            + bones[input.joints.w] * input.weights.w) * (1.0 / weight);
        normal = (world * vec4(input.normal, 0.0)).xyz;
        let col_x = cross(world[1].xyz, world[2].xyz);
        let col_y = cross(world[2].xyz, world[0].xyz);
        let col_z = cross(world[0].xyz, world[1].xyz);
        let determinant = dot(world[0].xyz, col_x);
        if abs(determinant) > 1e-20 {
            normal = mat3x3(col_x, col_y, col_z) * input.normal * sign(determinant);
            winding = select(0u, 1u, (determinant < 0.0) != mesh_mirrored);
        }
    }
    let position = (world * vec4(input.position, 1.0)).xyz;
    return Surface(frame.view_projection * vec4(position, 1.0), position, normal, input.uv, input.uv2, input.color, winding);
}

@vertex fn model_vertex(input: Vertex) -> Surface {
    return model_surface(input);
}

@vertex fn overlay_vertex(input: Vertex) -> Surface {
    var surface = model_surface(input);
    // Pull the lines slightly in front of their own surface to avoid depth flicker.
    surface.clip.z -= max(0.0, surface.clip.w) * 0.000004;
    return surface;
}

fn map_uv(input: Surface, slot: u32) -> vec2<f32> {
    let transform = material.uv_scale_offset[slot];
    let rotation = material.uv_rotation_set[slot];
    let p = select(input.uv, input.uv2, rotation.z > 0.5) * transform.xy;
    return vec2(p.x * rotation.x - p.y * rotation.y, p.x * rotation.y + p.y * rotation.x) + transform.zw;
}

fn mapped_normal(n: vec3<f32>, p: vec3<f32>, uv: vec2<f32>, sample: vec3<f32>) -> vec3<f32> {
    let dx = dpdx(p);
    let dy = dpdy(p);
    let ux = dpdx(uv);
    let uy = dpdy(uv);
    let tangent = cross(dy, n) * ux.x + cross(n, dx) * uy.x;
    let bitangent = cross(dy, n) * ux.y + cross(n, dx) * uy.y;
    let scale = inverseSqrt(max(max(dot(tangent, tangent), dot(bitangent, bitangent)), 1e-15));
    let mapped = vec3((sample.xy * 2.0 - 1.0) * material.surface.z, sample.z * 2.0 - 1.0);
    return normalize(tangent * (mapped.x * scale) + bitangent * (mapped.y * scale) + n * mapped.z);
}

fn light(n: vec3<f32>, view: vec3<f32>, albedo: vec3<f32>, roughness: f32, metal: f32) -> vec3<f32> {
    let key = normalize(vec3(0.49, 0.78, 0.54));
    let fill = normalize(vec3(-0.64, 0.27, -0.66));
    let diffuse = albedo * (1.0 - metal * 0.82);
    let sky = mix(vec3(0.21, 0.24, 0.28), vec3(0.54, 0.61, 0.68), n.y * 0.5 + 0.5);
    let shader_specular = mix(vec3(0.04), albedo, metal);
    let highlight = pow(max(dot(n, normalize(key + view)), 0.0), mix(100.0, 4.0, roughness));
    let edge = pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 4.0);
    return diffuse * (sky + vec3(1.0, 0.94, 0.86) * max(dot(n, key), 0.0) * 0.79
        + vec3(0.34, 0.47, 0.66) * max(dot(n, fill), 0.0) * 0.36)
        + shader_specular * (highlight * (1.15 - roughness * 0.6) + 0.20 + edge * 0.28);
}

@fragment fn model_fragment(input: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let base_texel = textureSample(base_map, base_sampler, map_uv(input, 0));
    let reflectance = textureSample(mr_map, mr_sampler, map_uv(input, 1));
    let uv_normal = map_uv(input, 2);
    let normal_texel = textureSample(normal_map, normal_sampler, uv_normal).xyz;
    let occlusion = textureSample(ao_map, ao_sampler, map_uv(input, 3)).r;
    let glow = textureSample(emissive_map, emissive_sampler, map_uv(input, 4)).rgb;
    let is_front = front != (input.winding != 0u);
    let normal = normalize(input.normal) * select(-1.0, 1.0, is_front);
    let map_normal = mapped_normal(normal, input.world, uv_normal, normal_texel);
    let base = base_texel.rgb * material.color.rgb * input.color.rgb;
    let alpha = base_texel.a * material.color.a * input.color.a;
    if !is_front && material.sidedness.x < 0.5 { discard; }
    if material.flags.x > 0.5 && material.flags.x < 1.5 && alpha < material.flags.y { discard; }
    let output_alpha = select(1.0, alpha, material.flags.x > 1.5);
    if material.flags.z > 0.5 { return vec4(surface_out(base), output_alpha); }
    let view = normalize(frame.eye.xyz - input.world);
    let n = select(normal, map_normal, material.flags.w > 0.5);
    let shade = light(n, view, base, clamp(material.surface.y * reflectance.g, 0.025, 1.0),
        clamp(material.surface.x * reflectance.b, 0.0, 1.0));
    let color = shade * mix(1.0, occlusion, material.surface.w) + glow * material.emissive.rgb;
    return vec4(surface_out(color), output_alpha);
}

@fragment fn solid_fragment(input: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let is_front = front != (input.winding != 0u);
    let n = normalize(input.normal) * select(-1.0, 1.0, is_front);
    let shade = light(n, normalize(frame.eye.xyz - input.world), vec3(0.51, 0.58, 0.64), 0.72, 0.0);
    return vec4(surface_out(shade), 1.0);
}

@fragment fn wire_fragment() -> @location(0) vec4<f32> {
    return vec4(surface_out(srgb_to_linear(frame.wire_color.rgb)), 1.0);
}

fn overlay_color(input: Surface) -> vec4<f32> {
    let alpha = textureSample(base_map, base_sampler, map_uv(input, 0)).a * material.color.a * input.color.a;
    if material.flags.x > 0.5 && material.flags.x < 1.5 && alpha < material.flags.y { discard; }
    let opacity = select(1.0, alpha, material.flags.x > 1.5);
    return vec4(surface_out(srgb_to_linear(frame.wire_color.rgb)), 0.85 * opacity);
}

@fragment fn overlay_face_fragment(input: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let color = overlay_color(input);
    let is_front = front != (input.winding != 0u);
    if !is_front && material.sidedness.x < 0.5 { discard; }
    return color;
}

@fragment fn overlay_edge_fragment(input: Surface) -> @location(0) vec4<f32> {
    return overlay_color(input);
}
