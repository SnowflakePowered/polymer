struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vertex(@location(0) point: vec2f) -> Vertex {
    return Vertex(vec4f(point * vec2f(2, -2) + vec2f(-1, 1), 0, 1), point);
}

fn distance_to_edge(p: vec2f, half_size: f32, radius: f32) -> f32 {
    let q = abs(p) - (half_size - radius);
    return length(max(q, vec2f(0))) + min(max(q.x, q.y), 0.0) - radius;
}
