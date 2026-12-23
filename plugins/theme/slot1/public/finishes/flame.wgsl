const LUMA: vec3<f32> = vec3<f32>(0.299, 0.587, 0.114);

fn motion_hash(q: vec3<f32>) -> f32 {
    let p = fract(q * 0.3183099 + 0.1) * 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}

fn motion_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let g = fract(p);
    let f = g * g * (3.0 - 2.0 * g);
    let e = vec2<f32>(1.0, 0.0);
    return mix(
        mix(mix(motion_hash(i), motion_hash(i + e.xyy), f.x), mix(motion_hash(i + e.yxy), motion_hash(i + e.xxy), f.x), f.y),
        mix(mix(motion_hash(i + e.yyx), motion_hash(i + e.xyx), f.x), mix(motion_hash(i + e.yxx), motion_hash(i + e.xxx), f.x), f.y),
        f.z,
    );
}

fn motion_fbm(start: vec3<f32>) -> f32 {
    var p = start;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 3; i++) {
        v += a * motion_noise(p);
        p = p * 2.02 + vec3<f32>(3.1, 1.7, 4.3);
        a *= 0.5;
    }
    return v / 0.875;
}

fn casing(input: FinishInput) -> Surface {
    var surface = sample_surface(input, input.uv);
    let textured = mix(vec3<f32>(1.0), surface.base.rgb, 0.15);
    surface.base = vec4<f32>(material.color.rgb * dot(textured, LUMA), 1.0);
    surface.metallic = clamp(surface.metallic * 0.2, 0.0, 1.0);
    return surface;
}

const FLAME_CORE: vec3<f32> = vec3<f32>(1.0, 0.8481, 0.3185);
const FLAME_MID: vec3<f32> = vec3<f32>(1.0, 0.1473, 0.0031);
const FLAME_EDGE: vec3<f32> = vec3<f32>(0.2633, 0.0031, 0.0);
const FLAME_HEIGHT: f32 = 0.8;
const FLAME_INTENSITY: f32 = 2.4;

fn finish(input: FinishInput) -> Surface {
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
