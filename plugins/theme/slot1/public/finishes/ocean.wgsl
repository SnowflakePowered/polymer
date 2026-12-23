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

const CAUSTIC_COLOR: vec3<f32> = vec3<f32>(0.448, 1.0, 1.0);
const CAUSTIC_SCALE: f32 = 6.0;
const CAUSTIC_INTENSITY: f32 = 1.6;

fn finish(input: FinishInput) -> Surface {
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
