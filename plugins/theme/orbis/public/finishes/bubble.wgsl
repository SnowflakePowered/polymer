const DIFFUSE: f32 = 0.96429;
const SPECULAR: f32 = 0.16;
const SPECULAR_POWER: f32 = 153.757;
const FRESNEL: f32 = 0.80433;
const REFRACTION: f32 = -0.05357;
const LIGHT: vec3<f32> = vec3<f32>(0.24, 0.3, 0.92);
const RIM: vec3<f32> = vec3<f32>(0.8, 0.95, 1.0);
const FOCUS: vec3<f32> = vec3<f32>(0.02, 0.72, 1.0);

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
    let focus = material.params.x * (0.8 + 0.2 * sin(input.time * 3.2));
    let plane = vec2<f32>(input.uv.x - 0.5, 0.5 - input.uv.y) * 2.0;
    let sphere = vec3<f32>(plane, sqrt(max(1.0 - dot(plane, plane), 0.0)));
    let light = normalize(LIGHT);
    let facing = clamp(dot(input.geometric, input.view), 0.0, 1.0);
    let edge = pow(1.0 - facing, 2.0);
    let around = plane / max(length(plane), 0.001);
    let sky = 0.55 + 0.45 * max(dot(around, vec2<f32>(-0.64, 0.77)), 0.0) + 0.75 * max(-around.y, 0.0);
    let rim = clamp(edge * sky * FRESNEL * 2.1, 0.0, 1.0);
    let lit = max(dot(sphere, light), 0.0);
    let halfway = normalize(light + input.view);
    let gloss = pow(max(dot(sphere, halfway), 0.0), 14.0) * SPECULAR
        + pow(max(dot(input.geometric, halfway), 0.0), SPECULAR_POWER) * SPECULAR * 0.5;
    var color = icon(input.uv) * DIFFUSE * (0.5 + 0.56 * lit) + gloss;
    color = mix(color, RIM, rim);
    color = mix(color, color * 0.55 + FOCUS * 0.6, focus * (0.4 + 0.6 * edge));

    var surface: Surface;
    surface.base = vec4<f32>(vec3<f32>(0.0), mix(1.0, clamp(0.26 + gloss * 2.0 + rim, 0.0, 1.0), glass));
    surface.metallic = 0.0;
    surface.roughness = 1.0;
    surface.normal = input.geometric;
    surface.occlusion = 0.0;
    surface.emission = unlit(color);
    return surface;
}
