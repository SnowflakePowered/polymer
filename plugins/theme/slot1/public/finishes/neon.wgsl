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

const GRID_DENSITY: f32 = 10.0;
const LINE_WIDTH: f32 = 0.05;
const NEON_INTENSITY: f32 = 3.0;

fn finish(input: FinishInput) -> Surface {
    var surface = casing(input);
    let p = input.object;
    let up = normalize(input.up);
    let t = input.time;
    let rotation = mat3x3<f32>(globals.model[0].xyz, globals.model[1].xyz, globals.model[2].xyz);
    let normal = normalize(transpose(rotation) * input.geometric);
    let q = p * GRID_DENSITY - up * t * 0.6;
    let d = abs(fract(q + 0.5) - 0.5);
    let facing = 1.0 - smoothstep(vec3<f32>(0.6), vec3<f32>(0.9), abs(normal));
    let lines = smoothstep(vec3<f32>(LINE_WIDTH), vec3<f32>(0.0), d) * facing;
    let grid = max(lines.x, max(lines.y, lines.z));
    let scan = smoothstep(0.06, 0.0, abs(fract(dot(p, up) - t * 0.25) - 0.5));
    let glow = normalize(material.color.rgb + 0.05) * 1.4;
    surface.base = vec4<f32>(vec3<f32>(0.02) + surface.base.rgb * 0.05, 1.0);
    surface.emission = glow * (grid + scan * 0.6) * NEON_INTENSITY * surface.occlusion;
    surface.roughness = 0.3;
    surface.metallic = 0.2;
    return surface;
}
