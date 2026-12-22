const ALBEDO_IMPACT: f32 = 0.05;
const METALLIC_SCALE: f32 = 0.0;
const METALLIC_IMPACT: f32 = 1.0;
const ROUGHNESS_SCALE: f32 = 0.35;
const AO_STRENGTH: f32 = 0.6;
const COAT: f32 = 1.0;
const OILYNESS: f32 = 0.04;
const RIM_AMOUNT: f32 = 0.45;
const RIM_SHAPE: f32 = 3.4;
const RIM_COLOR: vec3<f32> = vec3<f32>(0.6921, 0.7678, 0.8276);
const REFRACTION_STRENGTH: f32 = 0.62;
const GLASS_BLUR: f32 = 0.25;

fn finish(input: FinishInput) -> Surface {
    var surface = sample_surface(input, input.uv);
    let textured = mix(vec3<f32>(1.0), surface.base.rgb, ALBEDO_IMPACT);
    let tint = material.color.rgb;
    surface.metallic = clamp(mix(1.0, surface.metallic, METALLIC_IMPACT) * METALLIC_SCALE, 0.0, 1.0);
    surface.roughness = clamp(surface.roughness * ROUGHNESS_SCALE, 0.01, 1.0);
    surface.occlusion = mix(1.0, surface.occlusion, AO_STRENGTH);
    let fresnel = clamp(1.0 - dot(input.geometric, input.view), 0.0, 1.0);
    let behind = normalize(-input.view - (input.geometric * fresnel + surface.normal - input.geometric) * REFRACTION_STRENGTH);
    let glass = environment(behind, GLASS_BLUR);
    var albedo = tint * dot(textured, vec3<f32>(0.299, 0.587, 0.114)) * mix(vec3<f32>(1.0), glass, COAT);
    albedo = mix(albedo, RIM_COLOR * tint, pow(fresnel, RIM_SHAPE) * RIM_AMOUNT);
    albedo = max(albedo - vec3<f32>((sin(input.geometric.xy * 10.0) * 0.5 + 0.5) * (0.1 * OILYNESS), 0.0), vec3<f32>(0.0));
    surface.base = vec4<f32>(albedo, 1.0);
    surface.emission = albedo * COAT;
    return surface;
}
