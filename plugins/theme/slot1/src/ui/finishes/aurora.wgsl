const AURORA_LOW: vec3<f32> = vec3<f32>(0.01, 1.0, 0.2633);
const AURORA_HIGH: vec3<f32> = vec3<f32>(0.3185, 0.0509, 1.0);
const BODY_DARKNESS: f32 = 0.7;
const AURORA_INTENSITY: f32 = 2.0;

fn coating(input: FinishInput) -> Surface {
    var surface = casing(input);
    let p = input.object;
    let t = input.time;
    let h = dot(p, normalize(input.up));
    let wave = motion_fbm(vec3<f32>(p.x * 1.6, p.z * 1.6, t * 0.12) + p * 0.5);
    let band = 0.5 + 0.5 * sin((h + wave * 0.7) * 9.0 + t * 0.7);
    let rays = pow(band, 5.0) * (0.55 + 0.45 * motion_noise(vec3<f32>(p.x, p.z, h) * 22.0 + vec3<f32>(0.0, 0.0, t)));
    let color = mix(AURORA_LOW, AURORA_HIGH, clamp(h + 0.5 + wave * 0.4 - 0.2, 0.0, 1.0));
    surface.base = vec4<f32>(surface.base.rgb * (1.0 - BODY_DARKNESS), 1.0);
    surface.emission = color * rays * AURORA_INTENSITY * surface.occlusion;
    surface.roughness = 0.35;
    return surface;
}
