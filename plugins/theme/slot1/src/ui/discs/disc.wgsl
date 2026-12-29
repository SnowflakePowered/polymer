const DISC_HOLE: f32 = 0.05;
const DISC_LABEL: f32 = 0.35;
const DISC_EDGE: f32 = 0.4845;
const DISC_HUB: f32 = 0.161;
const DISC_RIM: f32 = 0.4775;
const SCAN_INSET: f32 = 0.96;

fn spectral_bump(x: f32, center: f32, width: f32) -> f32 {
    let t = (x - center) / width;
    return exp(-t * t);
}

fn wavelength_to_rgb(w: f32) -> vec3<f32> {
    let visible = smoothstep(370.0, 410.0, w) * (1.0 - smoothstep(680.0, 745.0, w));
    let r = spectral_bump(w, 605.0, 52.0) + 0.45 * spectral_bump(w, 432.0, 26.0);
    return vec3<f32>(r, spectral_bump(w, 545.0, 56.0), spectral_bump(w, 462.0, 48.0)) * visible;
}

fn grating(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, across: vec3<f32>, along: vec3<f32>) -> vec3<f32> {
    let h = normalize(v + l);
    let spread = dot(h, along);
    let lobe = exp(-spread * spread * 15.0);
    let path = abs(dot(across, l) + dot(across, v)) * 956.0;
    var spectrum = vec3<f32>(0.0);
    for (var order = 1; order <= 4; order++) {
        spectrum += wavelength_to_rgb(path / f32(order)) / f32(order);
    }
    let fresnel = mix(0.25, 1.0, pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 0.132));
    let color = spectrum * lobe * fresnel;
    let luma = dot(color, vec3<f32>(0.299, 0.587, 0.114));
    return mix(vec3<f32>(luma), color, 0.65) * 1.2;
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
    if (label && scan && radius >= artwork_radius) {
        surface.base = vec4<f32>(0.88, 0.88, 0.88, 1.0);
        surface.metallic = 0.3;
        surface.roughness = 0.4;
        surface.emission = vec3<f32>(0.0);
        return surface;
    }
    let artwork = label && radius >= select(DISC_HOLE, DISC_HUB, scan) && radius < artwork_radius;
    let sampled = surface.base;
    surface.base = select(vec4<f32>(0.8, 0.8, 0.8, 1.0), sampled, artwork);
    surface.metallic = select(1.0, select(0.0, 0.15, scan), artwork);
    surface.roughness = select(0.1, select(0.8, 0.45, scan), artwork);
    let mask = select(1.0, select(0.2, 0.1, scan), artwork);
    let across = normalize(input.tangent * centered.x + input.bitangent * centered.y + input.geometric * 1e-4);
    let along = cross(input.geometric, across);
    let light = normalize(mix(normalize(globals.key_direction.xyz), input.view, 0.35));
    surface.emission = grating(input.geometric, input.view, light, across, along) * mask;
    if (!artwork) { return surface; }
    return foil(input, uv, surface);
}
