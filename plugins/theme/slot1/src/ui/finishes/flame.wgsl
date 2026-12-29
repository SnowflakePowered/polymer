const FLAME_CORE: vec3<f32> = vec3<f32>(1.0, 0.8481, 0.3185);
const FLAME_MID: vec3<f32> = vec3<f32>(1.0, 0.1473, 0.0031);
const FLAME_EDGE: vec3<f32> = vec3<f32>(0.2633, 0.0031, 0.0);
const FLAME_HEIGHT: f32 = 0.8;
const FLAME_INTENSITY: f32 = 2.4;

fn coating(input: FinishInput) -> Surface {
    var surface = casing(input);
    let p = input.object;
    let up = normalize(input.up);
    let t = input.time;
    let h = dot(p, up) + 0.5;
    let q = p * 3.2 - up * t * 1.7;
    let warp = motion_fbm(q * 0.6 + vec3<f32>(0.0, t * 0.3, 0.0));
    let n = motion_fbm(q + warp * 0.9);
    let fire = smoothstep(0.08, 0.85, n * 1.55 - h / FLAME_HEIGHT);
    var color = mix(FLAME_EDGE, FLAME_MID, smoothstep(0.0, 0.45, fire));
    color = mix(color, FLAME_CORE, smoothstep(0.55, 1.0, fire));
    let albedo = surface.base.rgb;
    surface.base = vec4<f32>(mix(albedo, albedo * 0.2 + color * 0.25, fire), 1.0);
    surface.emission = color * fire * FLAME_INTENSITY * surface.occlusion;
    surface.roughness = clamp(mix(surface.roughness, 0.6, fire), 0.01, 1.0);
    return surface;
}
