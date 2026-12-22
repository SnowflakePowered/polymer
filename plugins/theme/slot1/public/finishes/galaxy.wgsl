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

const NEBULA_A: vec3<f32> = vec3<f32>(0.2633, 0.0196, 0.89);
const NEBULA_B: vec3<f32> = vec3<f32>(0.01, 0.2633, 1.0);
const TINT_NEBULA: f32 = 0.4;
const NEBULA_INTENSITY: f32 = 0.9;
const STAR_DENSITY: f32 = 26.0;
const STAR_INTENSITY: f32 = 4.0;

fn finish(input: FinishInput) -> Surface {
    var surface = casing(input);
    let p = input.object;
    let t = input.time;
    let n1 = motion_fbm(p * 2.4 + vec3<f32>(t * 0.03, 0.0, t * 0.02));
    let n2 = motion_fbm(p * 3.8 - vec3<f32>(0.0, t * 0.035, 0.0) + 7.0);
    let nebula = mix(NEBULA_A, material.color.rgb, TINT_NEBULA) * smoothstep(0.45, 0.9, n1) + NEBULA_B * smoothstep(0.5, 0.95, n2);
    let cell_pos = p * STAR_DENSITY;
    let cell = floor(cell_pos);
    let offset = vec3<f32>(motion_hash(cell + 1.3), motion_hash(cell + 2.7), motion_hash(cell + 5.1)) - 0.5;
    let seed = motion_hash(cell);
    let star = smoothstep(0.14, 0.0, length(fract(cell_pos) - 0.5 - offset * 0.6)) * step(0.72, seed);
    let twinkle = 0.35 + 0.65 * (0.5 + 0.5 * sin(t * 3.0 + seed * 60.0));
    surface.base = vec4<f32>(surface.base.rgb * 0.12 + nebula * 0.1, 1.0);
    surface.emission = (nebula * NEBULA_INTENSITY + vec3<f32>(star * twinkle * STAR_INTENSITY)) * surface.occlusion;
    surface.roughness = 0.3;
    surface.metallic = 0.15;
    return surface;
}
