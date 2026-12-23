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

const LAVA_HOT: vec3<f32> = vec3<f32>(1.0, 0.2633, 0.0072);
const LAVA_WARM: vec3<f32> = vec3<f32>(0.5225, 0.0072, 0.0);
const CRACK_WIDTH: f32 = 0.22;
const LAVA_INTENSITY: f32 = 2.6;

fn finish(input: FinishInput) -> Surface {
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
