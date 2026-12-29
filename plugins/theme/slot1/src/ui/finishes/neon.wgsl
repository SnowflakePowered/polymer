const GRID_DENSITY: f32 = 10.0;
const LINE_WIDTH: f32 = 0.05;
const NEON_INTENSITY: f32 = 3.0;

fn coating(input: FinishInput) -> Surface {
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
