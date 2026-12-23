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

const IRIDESCENCE: f32 = 0.75;
const FILM_SPREAD: f32 = 1.6;
const RIM_GLOW: f32 = 0.6;
const CLEARCOAT: f32 = 0.8;

fn finish(input: FinishInput) -> Surface {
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
