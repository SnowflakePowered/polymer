const DIFFUSE: f32 = 0.96429;
const SPOT: f32 = 0.8;
const SPOT_POWER: f32 = 153.757;
const GLOW: f32 = 0.34;
const GLOW_POWER: f32 = 16.0;
const FRESNEL: f32 = 3.3;
const REFRACTION: f32 = -0.05357;
const FLATNESS: f32 = 0.46;
const RIM: vec3<f32> = vec3<f32>(0.62, 0.92, 1.0);
const GLASS: vec3<f32> = vec3<f32>(0.74, 0.86, 1.0);
const BACK: vec3<f32> = vec3<f32>(0.8, 0.95, 1.0);

fn unlit(color: vec3<f32>) -> vec3<f32> {
    let y = clamp(color, vec3<f32>(0.0), vec3<f32>(0.985));
    let a = 2.51 - 2.43 * y;
    let b = 0.03 - 0.59 * y;
    return (sqrt(b * b + 0.56 * a * y) - b) / (2.0 * a);
}

fn icon(uv: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(base_color_texture));
    let offset = uv - 0.5;
    let lens = 1.0 + REFRACTION * (1.0 - 4.0 * dot(offset, offset));
    let texel = textureSample(base_color_texture, texture_sampler, 0.5 + offset * lens * min(size.x, size.y) / size);
    return mix(material.color.rgb, texel.rgb, texel.a * material.params.z);
}

fn finish(input: FinishInput) -> Surface {
    let glass = material.params.y;
    let sphere = normalize(input.geometric * vec3<f32>(1.0, 1.0, FLATNESS));
    let spot = vec2<f32>(-0.53 * material.params.x, 0.38 + 0.33 * material.params.w);
    let shine = max(dot(sphere, vec3<f32>(spot, sqrt(1.0 - dot(spot, spot)))), 0.0);
    let glow = pow(shine, GLOW_POWER) * GLOW;
    let gloss = pow(shine, SPOT_POWER) * SPOT + glow;
    let edge = pow(1.0 - clamp(sphere.z, 0.0, 1.0), FRESNEL);
    let below = smoothstep(-0.75, 1.0, -sphere.y);
    let front = smoothstep(-0.02, 0.02, input.object.z);

    let picture = icon(input.uv) * DIFFUSE * (0.78 + 0.22 * shine);
    let solid = mix(BACK * (0.8 + 0.2 * shine), picture, front) + gloss;
    let color = mix(mix(solid, GLASS + gloss, glass * step(0.99, glass)), RIM, edge * below);
    let clear = clamp(0.04 + glow * 1.1 + pow(edge, 0.7) * (0.4 + 0.6 * below), 0.0, 1.0);
    let opaque = (1.0 - 0.8 * edge * (1.0 - below)) * mix(0.72, 1.0, front);

    var surface: Surface;
    surface.base = vec4<f32>(vec3<f32>(0.0), mix(opaque, clear, glass));
    surface.metallic = 0.0;
    surface.roughness = 1.0;
    surface.normal = input.geometric;
    surface.occlusion = 0.0;
    surface.emission = unlit(color);
    return surface;
}
