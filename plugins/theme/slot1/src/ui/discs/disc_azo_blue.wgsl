const DISC_HOLE: f32 = 0.05;
const DISC_LABEL: f32 = 0.35;
const DISC_EDGE: f32 = 0.4845;
const DISC_HUB: f32 = 0.161;
const DISC_RIM: f32 = 0.4775;
const SCAN_INSET: f32 = 0.96;
const HUB_RADIUS: f32 = 0.145;
const RING_RADIUS: f32 = 0.484;
const HUB_MIX: f32 = 0.653;
const METAL_COLOR: vec3<f32> = vec3<f32>(0.6038, 0.6038, 0.6038);
const TINT: vec3<f32> = vec3<f32>(0.0072, 0.0397, 0.3185);
const DYE_METALLIC: f32 = 0.75;
const METAL_TINT: f32 = 0.35;
const DIFFRACTION_TINT: f32 = 0.55;
const PAPER_ROUGHNESS: f32 = 0.1;
const RIM_ROUGHNESS: f32 = 0.088;
const DIFFRACTION_INTENSITY: f32 = 1.0;
const DIFFRACTION_SATURATION: f32 = 0.8;
const GROOVE_SPACING: f32 = 956.274;
const LABEL_DIFFRACTION: f32 = 0.93;
const SHEEN_INTENSITY: f32 = 2.0;
const CLEARCOAT: f32 = 0.6;
const TILT_GAIN: f32 = 8.0;

fn hash21(seed: vec2<f32>) -> f32 {
    var p = fract(seed * vec2<f32>(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn value_noise(position: vec2<f32>) -> f32 {
    let cell = floor(position);
    let f = fract(position);
    let u = f * f * (3.0 - 2.0 * f);
    let bottom = mix(hash21(cell), hash21(cell + vec2<f32>(1.0, 0.0)), u.x);
    let top = mix(hash21(cell + vec2<f32>(0.0, 1.0)), hash21(cell + vec2<f32>(1.0, 1.0)), u.x);
    return mix(bottom, top, u.y);
}

fn spectral_bump(x: f32, center: f32, width: f32) -> f32 {
    let t = (x - center) / width;
    return exp(-t * t);
}

fn wavelength_to_rgb(w: f32) -> vec3<f32> {
    let visible = smoothstep(370.0, 410.0, w) * (1.0 - smoothstep(680.0, 745.0, w));
    let r = spectral_bump(w, 605.0, 52.0) + 0.45 * spectral_bump(w, 432.0, 26.0);
    return vec3<f32>(r, spectral_bump(w, 545.0, 56.0), spectral_bump(w, 462.0, 48.0)) * visible;
}

fn tilt(direction: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let axial = dot(direction, n);
    return normalize(n * axial + (direction - n * axial) * TILT_GAIN);
}

fn grating(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, view: vec3<f32>, across: vec3<f32>, along: vec3<f32>, spacing: f32, intensity: f32, saturation: f32) -> vec3<f32> {
    let h = normalize(v + l);
    let spread = dot(h, along);
    let lobe = exp(-spread * spread * 15.121);
    let path = abs(dot(across, l) + dot(across, v)) * spacing;
    var spectrum = vec3<f32>(0.0);
    for (var order = 1; order <= 4; order++) {
        spectrum += wavelength_to_rgb(path / f32(order)) / f32(order);
    }
    let fresnel = mix(0.25, 1.0, pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 0.132));
    let color = spectrum * lobe * fresnel;
    let luma = dot(color, vec3<f32>(0.299, 0.587, 0.114));
    return mix(vec3<f32>(luma), color, saturation) * intensity;
}

fn gloss(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, along: vec3<f32>, base: vec3<f32>, metallic: f32, roughness: f32) -> vec3<f32> {
    let reflected = reflect(-v, n);
    let facing = 1.0 - clamp(dot(n, v), 0.0, 1.0);
    let reflectivity = mix(mix(0.04, 1.0, pow(facing, 2.5)), 1.0, metallic) * (1.0 - roughness * 0.75);
    let env = environment(reflected, roughness) * mix(vec3<f32>(1.0), base, metallic) * reflectivity;
    let h = normalize(v + l);
    let spread = dot(h, along);
    let sheen = pow(max(dot(n, h), 0.0), 90.0) * exp(-spread * spread * 40.0) * SHEEN_INTENSITY * (1.0 - roughness);
    let key = direct(n, v, normalize(globals.key_direction.xyz), globals.key_color.rgb, vec3<f32>(0.0), vec3<f32>(0.04), 0.0025);
    let fill = direct(n, v, normalize(globals.fill_direction.xyz), globals.fill_color.rgb, vec3<f32>(0.0), vec3<f32>(0.04), 0.0025);
    let coat = environment(reflected, 0.05) * (0.04 + 0.96 * pow(facing, 5.0)) + key + fill;
    return env * (1.0 - metallic) + vec3<f32>(sheen) + coat * CLEARCOAT;
}

fn dye(input: FinishInput, sampled: Surface, centered: vec2<f32>, across: vec3<f32>, along: vec3<f32>, light: vec3<f32>) -> Surface {
    var surface = sampled;
    let radius = length(centered);
    let hub = radius < HUB_RADIUS;
    let rim = radius > RING_RADIUS;
    let metal = mix(METAL_COLOR, METAL_COLOR * TINT, METAL_TINT);
    let base = select(select(TINT, metal, rim), mix(metal, TINT, HUB_MIX), hub);
    surface.base = vec4<f32>(base, 1.0);
    surface.metallic = select(select(DYE_METALLIC, 1.0, rim), mix(1.0, DYE_METALLIC, HUB_MIX), hub);
    surface.roughness = select(select(PAPER_ROUGHNESS, RIM_ROUGHNESS, rim), mix(RIM_ROUGHNESS, PAPER_ROUGHNESS, HUB_MIX), hub);
    let inner = smoothstep(HUB_RADIUS - 0.01, HUB_RADIUS + 0.01, radius);
    let outer = smoothstep(RING_RADIUS - 0.01, RING_RADIUS + 0.01, radius);
    let mask = max(max(1.0 - inner, outer), inner * (1.0 - outer) * LABEL_DIFFRACTION);
    let wobble = value_noise(vec2<f32>(radius * 900.0, centered.x * 40.0)) - 0.5;
    let spacing = GROOVE_SPACING * (1.0 + wobble * 0.1);
    let n = input.geometric;
    let hue = TINT / max(max(TINT.r, max(TINT.g, TINT.b)), 0.05);
    let diffraction = grating(n, tilt(input.view, n), tilt(light, n), input.view, across, along, spacing, DIFFRACTION_INTENSITY, DIFFRACTION_SATURATION);
    surface.emission = diffraction * mask * mix(vec3<f32>(1.0), hue, DIFFRACTION_TINT) + gloss(n, input.view, light, along, base, surface.metallic, surface.roughness);
    return surface;
}

fn finish(input: FinishInput) -> Surface {
    let label = material.params.z > 0.0;
    let scan = material.params.w >= 10000.0;
    let centered = input.uv - vec2<f32>(0.5);
    let radius = length(centered);
    let artwork_radius = select(DISC_LABEL, DISC_RIM, scan);
    let uv = select(input.uv, centered / select(DISC_LABEL, DISC_RIM / SCAN_INSET, scan) * 0.5 + vec2<f32>(0.5), label);
    var surface = sample_surface(input, framed_uv(uv));
    if (label && (radius > DISC_EDGE || radius < DISC_HOLE * 0.5)) {
        discard;
    }
    let across = normalize(input.tangent * centered.x + input.bitangent * centered.y + input.geometric * 1e-4);
    let along = cross(input.geometric, across);
    let light = normalize(mix(normalize(globals.key_direction.xyz), input.view, 0.35));
    if (!(label && radius >= select(DISC_HOLE, DISC_HUB, scan) && radius < artwork_radius)) {
        return dye(input, surface, centered, across, along, light);
    }
    surface.metallic = select(0.0, 0.15, scan);
    surface.roughness = select(0.8, 0.45, scan);
    surface.emission = grating(input.geometric, input.view, light, input.view, across, along, 956.274, 1.2, 0.65) * select(0.2, 0.1, scan);
    return foil(input, uv, surface);
}
