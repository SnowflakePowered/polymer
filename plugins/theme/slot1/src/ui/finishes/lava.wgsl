const LAVA_HOT: vec3<f32> = vec3<f32>(1.0, 0.2633, 0.0072);
const LAVA_WARM: vec3<f32> = vec3<f32>(0.5225, 0.0072, 0.0);
const CRACK_WIDTH: f32 = 0.22;
const LAVA_INTENSITY: f32 = 2.6;

fn coating(input: FinishInput) -> Surface {
    var surface = casing(input);
    let p = input.object;
    let t = input.time;
    let n = motion_fbm(p * 2.4 + vec3<f32>(t * 0.06, -t * 0.04, t * 0.05));
    let ridge = 1.0 - abs(n * 2.0 - 1.0);
    let crack = smoothstep(1.0 - CRACK_WIDTH, 1.0, ridge);
    let pulse = 0.7 + 0.3 * sin(t * 1.8 + n * 14.0);
    let glow = mix(LAVA_WARM, LAVA_HOT, crack * pulse);
    let crust = surface.base.rgb * (0.45 + 0.55 * motion_noise(p * 18.0));
    surface.base = vec4<f32>(mix(crust, glow * 0.15, crack), 1.0);
    surface.emission = glow * crack * pulse * LAVA_INTENSITY * surface.occlusion;
    surface.roughness = mix(0.9, 0.35, crack);
    surface.metallic = 0.0;
    return surface;
}
