const ALBEDO_IMPACT: f32 = 0.1;
const ROUGHNESS_SCALE: f32 = 0.8;
const OILYNESS: f32 = 0.09;
const RIM_AMOUNT: f32 = 0.6;
const RIM_SHAPE: f32 = 2.9;
const RIM_COLOR: vec3<f32> = vec3<f32>(0.448, 0.7106, 0.8481);
const GLITTER_COLOR: vec3<f32> = vec3<f32>(1.0);
const GLITTER_DENSITY: f32 = 170.0;
const GLITTER_SIZE: f32 = 0.22;
const GLITTER_COVERAGE: f32 = 0.32;
const GLITTER_SHARPNESS: f32 = 18.0;
const GLITTER_INTENSITY: f32 = 2.5;

fn hash21(q: vec2<f32>) -> f32 {
    var p = fract(q * vec2<f32>(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn glitter_flecks(uv: vec2<f32>, view: vec3<f32>) -> vec3<f32> {
    let cell = uv * GLITTER_DENSITY;
    let id = floor(cell);
    let f = fract(cell) - 0.5;
    if (hash21(id + 17.13) > GLITTER_COVERAGE) {
        return vec3<f32>(0.0);
    }
    let jitter = vec2<f32>(hash21(id + 1.7), hash21(id + 5.3)) - 0.5;
    let shape = smoothstep(GLITTER_SIZE, 0.0, length(f - jitter * 0.6));
    let tilt = vec2<f32>(hash21(id + 3.7), hash21(id + 9.1)) * 2.0 - 1.0;
    let facet = normalize(vec3<f32>(tilt, 1.0));
    let spark = pow(clamp(dot(facet, normalize(view)), 0.0, 1.0), GLITTER_SHARPNESS);
    return GLITTER_COLOR * shape * spark * GLITTER_INTENSITY;
}

fn finish(input: FinishInput) -> Surface {
    var surface = sample_surface(input, input.uv);
    let textured = mix(vec3<f32>(1.0), surface.base.rgb, ALBEDO_IMPACT);
    let tint = material.color.rgb;
    var albedo = tint * dot(textured, vec3<f32>(0.299, 0.587, 0.114));
    let fresnel = clamp(1.0 - dot(input.geometric, input.view), 0.0, 1.0);
    albedo = mix(albedo, RIM_COLOR * tint, pow(fresnel, RIM_SHAPE) * RIM_AMOUNT);
    albedo -= vec3<f32>((sin(input.geometric.xy * 10.0) * 0.5 + 0.5) * (0.1 * OILYNESS), 0.0);
    let v = input.view;
    let local_view = vec3<f32>(dot(v, input.tangent), dot(v, input.bitangent), dot(v, input.geometric));
    surface.base = vec4<f32>(max(albedo, vec3<f32>(0.0)), 1.0);
    surface.emission = glitter_flecks(input.uv, local_view) * surface.occlusion;
    surface.roughness = clamp(surface.roughness * ROUGHNESS_SCALE, 0.01, 1.0);
    surface.metallic = 0.0;
    return surface;
}
