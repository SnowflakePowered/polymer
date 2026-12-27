struct Cursor {
    start: vec4f,
    end: vec4f,
    size: f32,
    roundness: f32,
    thickness: f32,
    phase: f32,
    corners: f32,
    unit: f32,
}

@group(0) @binding(0) var<uniform> cursor: Cursor;

fn perimeter(p: vec2f, half_size: f32, radius: f32) -> f32 {
    let flat = half_size - radius;
    let quarter = 2.0 * flat + 1.57079633 * radius;
    let v = abs(p);
    let q = max(v - flat, vec2f(0));
    let arc = atan2(q.x, max(0.00001, q.y)) * radius;
    let along = min(v.x, flat) + arc + max(0.0, flat - v.y);
    let right = select(along, 2.0 * quarter - along, p.y > 0.0);
    return sign(p.x) * right / (4.0 * quarter);
}

@fragment
fn fragment(input: Vertex) -> @location(0) vec4f {
    let p = (input.uv - 0.5) * cursor.size * 1.7;
    let width = cursor.thickness;
    let half_size = (cursor.size + width) * 0.5;
    let radius = min(half_size, cursor.size * cursor.roundness + width * 0.5);
    let sd = distance_to_edge(p, half_size, radius);
    let aa = max(fwidth(sd) * 0.5, 0.4);
    let t = perimeter(p, half_size, radius);
    let sweep = 0.5 - 0.5 * cos((t - cursor.phase) * 6.28318531);
    let fraction = select(clamp(0.5 + p.y / (half_size * 2.0), 0.0, 1.0), sweep, cursor.phase >= 0.0);
    let color = mix(cursor.start, cursor.end, fraction);
    var d = abs(sd);
    if cursor.corners > 0.0 {
        let arm = min(half_size * 0.8, clamp(cursor.size * 0.25, 18.0 * cursor.unit, 32.0 * cursor.unit));
        let cut = max(0.0, half_size - arm - min(abs(p.x), abs(p.y)));
        d = length(vec2f(sd, cut));
    }
    let line = 1.0 - smoothstep(-aa, aa, d - width * 0.5);
    let blur = min(cursor.size * 0.074, clamp(width * 0.7, cursor.unit * 4.0, cursor.unit * 14.0));
    let glow = exp(-0.5 * pow(max(0.0, d - width * 0.5) / blur, 2.0));
    let rim = clamp(width * 0.16, 1.5 * cursor.unit, 4.0 * cursor.unit);
    let edge = smoothstep(0.5 * width - rim - aa, 0.5 * width - aa, d);
    let alpha = color.a * mix(0.48 * glow, 1.0, line);
    return vec4f(mix(color.rgb, vec3f(1), edge * line * 0.35) * alpha, alpha);
}
