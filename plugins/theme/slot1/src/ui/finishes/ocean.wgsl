const CAUSTIC_COLOR: vec3<f32> = vec3<f32>(0.448, 1.0, 1.0);
const CAUSTIC_SCALE: f32 = 6.0;
const CAUSTIC_INTENSITY: f32 = 1.6;

fn coating(input: FinishInput) -> Surface {
    var surface = casing(input);
    let t = input.time;
    let q = input.object * CAUSTIC_SCALE;
    let c1 = motion_noise(q + vec3<f32>(t * 0.45, t * 0.3, -t * 0.25));
    let c2 = motion_noise(q * 1.6 - vec3<f32>(t * 0.3, -t * 0.28, t * 0.4) + 3.0);
    let caustic = pow(1.0 - abs(c1 - c2), 10.0);
    let shimmer = mix(CAUSTIC_COLOR, material.color.rgb + 0.4, 0.3);
    surface.base = vec4<f32>(surface.base.rgb * (0.75 + 0.25 * c1), 1.0);
    surface.emission = shimmer * caustic * CAUSTIC_INTENSITY * surface.occlusion;
    surface.roughness = 0.25;
    surface.metallic = 0.0;
    return surface;
}
