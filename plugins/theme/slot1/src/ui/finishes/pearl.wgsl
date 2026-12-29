const IRIDESCENCE: f32 = 0.75;
const FILM_SPREAD: f32 = 1.6;
const RIM_GLOW: f32 = 0.6;
const CLEARCOAT: f32 = 0.8;

fn coating(input: FinishInput) -> Surface {
    var surface = casing(input);
    let t = input.time;
    let ndv = clamp(dot(input.geometric, input.view), 0.0, 1.0);
    let flow = motion_fbm(input.object * 2.0 + vec3<f32>(0.0, t * 0.12, t * 0.08));
    let phase = (1.0 - ndv) * FILM_SPREAD + flow * 1.4 + t * 0.04;
    let film = 0.5 + 0.5 * cos(6.28318 * (phase + vec3<f32>(0.0, 0.33, 0.67)));
    let fresnel = pow(1.0 - ndv, 3.0);
    let albedo = surface.base.rgb;
    let coat = environment(reflect(-input.view, input.geometric), 0.05) * (0.04 + 0.96 * pow(1.0 - ndv, 5.0)) * CLEARCOAT * 0.25;
    surface.base = vec4<f32>(mix(albedo, albedo * (0.55 + film * 0.75), IRIDESCENCE), 1.0);
    surface.emission = film * fresnel * RIM_GLOW * surface.occlusion + coat;
    surface.roughness = 0.16;
    surface.metallic = 0.35;
    return surface;
}
