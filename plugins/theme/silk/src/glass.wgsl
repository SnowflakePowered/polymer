struct Glass {
    screen: vec2f,
    unit: f32,
    roundness: f32,
    refraction: f32,
    strength: f32,
    blur: f32,
    count: f32,
    grid: vec4f,
    cells: array<vec4f, 64>,
}

@group(0) @binding(0) var<uniform> glass: Glass;
@group(0) @binding(1) var wallpaper: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

fn footprint(coord: vec2f) -> vec3f {
    if glass.grid.z > 0.0 {
        let cell = floor((coord - glass.grid.xy) / glass.grid.z);
        let rows = glass.cells[0].x;
        let index = cell.x * rows + cell.y;
        if any(cell < vec2f(0)) || cell.y >= rows || index >= glass.count {
            return vec3f(0);
        }
        let i = u32(index);
        if i < 252u && glass.cells[1u + i / 4u][i % 4u] > 0.0 { return vec3f(0); }
        return vec3f(glass.grid.xy + (cell + 0.5) * glass.grid.z, glass.grid.w);
    }
    for (var i = 0u; i < u32(glass.count); i++) {
        let tile = glass.cells[i];
        if all(abs(coord - tile.xy) <= vec2f(tile.z)) { return tile.xyz; }
    }
    return vec3f(0);
}

fn normal(p: vec2f, half_size: f32, r: f32) -> vec2f {
    let q = abs(p) - (half_size - r);
    let corner = max(q, vec2f(0));
    if length(corner) > 0.0001 { return sign(p) * normalize(corner); }
    return sign(p) * select(vec2f(0, 1), vec2f(1, 0), q.x >= q.y);
}

fn sample_wallpaper(uv: vec2f) -> vec4f {
    if glass.blur == 0.0 { return textureSampleLevel(wallpaper, linear_sampler, uv, 0); }
    let step_uv = glass.blur * glass.unit / glass.screen;
    var result = vec4f(0);
    for (var i = -2; i <= 2; i++) {
        for (var j = -2; j <= 2; j++) {
            let offset = vec2f(f32(i), f32(j));
            let weight = f32((3 - abs(i)) * (3 - abs(j)));
            result += weight * textureSampleLevel(wallpaper, linear_sampler, uv + offset * step_uv, 0);
        }
    }
    return result / 81.0;
}

@fragment
fn fragment(input: Vertex) -> @location(0) vec4f {
    let coord = input.uv * glass.screen;
    let tile = footprint(coord);
    if tile.z <= 0.0 { return vec4f(0); }
    let p = coord - tile.xy;
    let r = tile.z * 2.0 * glass.roundness;
    let sd = distance_to_edge(p, tile.z, r);
    let softness = glass.unit * 0.5;
    if sd >= softness { return vec4f(0); }
    let grad = normal(p, tile.z, min(1.5 * r, tile.z));
    let depth = glass.refraction * glass.unit;
    let x = clamp(1.0 + sd / max(0.001, 24.0 * depth), 0.0, 1.0);
    let d = -40.0 * depth * (1.0 - sqrt(1.0 - x * x));
    let content = sample_wallpaper(input.uv + d * grad / glass.screen);
    let outer = 1.0 - smoothstep(0.0, softness, sd);
    let inner = 1.0 - smoothstep(glass.unit, glass.unit + softness, -sd);
    let sheen = pow(abs(dot(grad, vec2f(0.70710678))), 0.6);
    let rim = mix(0.25, 1.0, sheen) * inner * glass.strength;
    return mix(content, vec4f(1), rim) * outer;
}
