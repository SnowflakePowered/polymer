struct Glass {
    size: vec2f,
    bend: f32,
    dispersion: f32,
    radii: vec4f,
    tint: f32,
    rim: f32,
    frost: f32,
    saturation: f32,
    brightness: f32,
    tone: f32,
    lens: f32,
    margin: f32,
}

@group(0) @binding(0) var<uniform> glass: Glass;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;

const TAPS: i32 = 48;
const GOLDEN_ANGLE: f32 = 2.39996323;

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
    let extent = glass.size + 2.0 * glass.margin;
    return textureSampleLevel(backdrop, filtering, (point + glass.margin) / extent, 0.0);
}

fn frosted(point: vec2f, radius: f32) -> vec4f {
    if radius <= 0.5 {
        return behind(point);
    }
    let spin = fract(52.9829189 * fract(dot(point, vec2f(0.06711056, 0.00583715)))) * 6.2831853;
    var total = vec4f(0.0);
    var weights = 0.0;
    for (var tap = 0; tap < TAPS; tap++) {
        let reach = sqrt((f32(tap) + 0.5) / f32(TAPS));
        let angle = f32(tap) * GOLDEN_ANGLE + spin;
        let weight = exp(-4.0 * reach * reach);
        total += weight * behind(point + radius * reach * vec2f(cos(angle), sin(angle)));
        weights += weight;
    }
    return total / weights;
}

fn vibrant(color: vec3f) -> vec3f {
    let luma = dot(color, vec3f(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3f(luma), color, glass.saturation) * glass.brightness, vec3f(0.0), vec3f(1.0));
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
    let band = max(glass.lens, 1.0);
    let depth = clamp(-edge / band, 0.0, 1.0);
    let shift = glass.bend * band * (1.0 - depth) * (1.0 - depth);
    let split = glass.dispersion * 0.35;
    let radius = glass.frost * mix(0.3, 1.0, depth);
    var color = frosted(point - normal * shift, radius);
    if split > 0.0 && shift > 0.25 {
        color.r = frosted(point - normal * shift * (1.0 + split), radius).r;
        color.b = frosted(point - normal * shift * (1.0 - split), radius).b;
    }
    let straight = select(color.rgb / color.a, vec3f(0.0), color.a <= 0.0);
    let body = mix(vibrant(straight) * color.a, vec3f(glass.tone), glass.tint);
    let alpha = mix(color.a, 1.0, glass.tint);
    let line = 1.0 - smoothstep(0.0, 1.5, -edge);
    let facing = abs(dot(normal, normalize(vec2f(-0.6, -0.8))));
    let sheen = glass.rim * (line * (0.35 + 0.65 * pow(facing, 3.0)) + 0.18 * pow(1.0 - depth, 3.0) * facing);
    let lit = body + vec3f(sheen) * (1.0 - body);
    return vec4f(lit, min(alpha + sheen, 1.0)) * coverage;
}
