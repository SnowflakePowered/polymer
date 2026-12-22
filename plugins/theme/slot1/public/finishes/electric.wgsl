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

const ARC_WIDTH: f32 = 0.035;
const ARC_INTENSITY: f32 = 3.5;
const BODY_DARKNESS: f32 = 0.8;

fn finish(input: FinishInput) -> Surface {
    var surface = casing(input);
    let t = input.time;
    let q = input.object * 3.0;
    let n1 = motion_fbm(q + vec3<f32>(0.0, 0.0, t * 0.9));
    let n2 = motion_fbm(q * 1.35 + vec3<f32>(t * 0.7, 0.0, 0.0) + 11.0);
    let arc1 = smoothstep(ARC_WIDTH, 0.0, abs(n1 - 0.5));
    let arc2 = smoothstep(ARC_WIDTH * 0.7, 0.0, abs(n2 - 0.5));
    let flicker = 0.45 + 0.55 * step(0.3, motion_hash(vec3<f32>(floor(t * 14.0), 1.0, 2.0)));
    let arcs = max(arc1, arc2 * 0.8) * flicker;
    let glow = normalize(material.color.rgb + 0.05) * 1.4;
    let color = mix(glow, vec3<f32>(1.0), arcs * arcs);
    surface.base = vec4<f32>(surface.base.rgb * (1.0 - BODY_DARKNESS), 1.0);
    surface.emission = color * arcs * ARC_INTENSITY * surface.occlusion;
    surface.roughness = 0.4;
    return surface;
}
