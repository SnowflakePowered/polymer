struct Glass {
    size: vec2f,
    bend: f32,
    dispersion: f32,
    radii: vec4f,
    tint: f32,
    rim: f32,
    padding: vec2f,
}

@group(0) @binding(0) var<uniform> glass: Glass;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

fn shape(point: vec2f) -> f32 {
    let half = glass.size * 0.5;
    let local = point - half;
    let side = select(glass.radii.wz, glass.radii.xy, local.y < 0.0);
    let radius = min(select(side.y, side.x, local.x < 0.0), min(half.x, half.y));
    let corner = abs(local) - half + radius;
    return min(max(corner.x, corner.y), 0.0) + length(max(corner, vec2f(0.0))) - radius;
}

fn behind(point: vec2f) -> vec4f {
    return textureSampleLevel(backdrop, filtering, point / glass.size, 0.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let point = position.xy;
    let edge = shape(point);
    let coverage = clamp(0.5 - edge, 0.0, 1.0);
    if coverage <= 0.0 {
        return vec4f(0.0);
    }
    let delta = vec2f(0.5, 0.0);
    let gradient = vec2f(
        shape(point + delta.xy) - shape(point - delta.xy),
        shape(point + delta.yx) - shape(point - delta.yx),
    );
    let normal = gradient / max(length(gradient), 1e-6);
    let bevel = max(min(glass.size.x, glass.size.y) * 0.3, 1.0);
    let depth = clamp(-edge / bevel, 0.0, 1.0);
    let shift = glass.bend * bevel * (1.0 - sqrt((2.0 - depth) * depth));
    let split = glass.dispersion * 0.35;
    let red = behind(point - normal * shift * (1.0 + split));
    let green = behind(point - normal * shift);
    let blue = behind(point - normal * shift * (1.0 - split));
    var color = vec4f(red.r, green.g, blue.b, green.a);
    color = vec4f(mix(color.rgb, vec3f(color.a), glass.tint * 0.12), color.a);
    let light = 0.5 + 0.5 * dot(normal, normalize(vec2f(-0.6, -0.8)));
    let highlight = glass.rim * pow(1.0 - depth, 6.0) * light;
    color = vec4f(color.rgb + vec3f(highlight), min(color.a + highlight, 1.0));
    return color * coverage;
}
