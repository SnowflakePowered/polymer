fn framed_uv(uv: vec2f) -> vec2f {
    if (material.params.z == 0.0) { return uv; }
    if (textureDimensions(base_color_texture).x == 1u) { discard; }
    let angle = radians(180.0 - f32(u32(material.params.w) % 400u));
    let rotation = mat2x2f(cos(angle), sin(angle), -sin(angle), cos(angle));
    return rotation * (uv - 0.5 - material.params.xy) / material.params.z + 0.5;
}

fn fleck(cell: vec2f) -> f32 {
    let q = fract(cell.xyx * vec3f(0.1031, 0.103, 0.0973));
    let p = q + dot(q, q.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

fn foil(input: FinishInput, uv: vec2f, paper: Surface) -> Surface {
    let style = u32(material.params.w) % 10000u / 400u;
    if (style == 0u) { return paper; }
    var s = paper;
    let eye = vec2f(dot(input.view, input.tangent), dot(input.view, input.bitangent));
    let p = uv - 0.5;
    let tilt = dot(eye, vec2f(1.8, 1.2));
    let band = p.x + 0.62 * p.y + tilt;
    let sheen = pow(0.5 + 0.5 * cos(band * 7.5), 4.0);
    let spectrum = 0.5 + 0.5 * cos(vec3f(0.0, 4.19, 2.09) + band * 15.0);
    let cell = floor(uv * 32.0);
    let seed = fleck(cell);
    let spark = pow(max(0.0, cos(40.0 * seed + 5.0 * tilt + input.time * 1.8)), 16.0);
    var tint = spectrum;
    var strength = 0.2 + 0.6 * sheen;
    switch style {
        case 1u: { strength *= 0.6 + 0.4 * sin(uv.y * 420.0); }
        case 2u: {
            tint = mix(vec3f(0.22, 0.08, 0.8), spectrum, seed);
            strength = 0.22 + spark * (1.0 - smoothstep(0.0, 0.34, length(fract(uv * 32.0) - 0.5)));
        }
        case 3u: { tint = vec3f(1.0, 0.57, 0.08); strength += 0.15 * fleck(floor(uv * 280.0)); }
        case 4u: { strength *= 0.6 + 0.4 * cos(42.0 * atan2(p.y, p.x) + tilt); }
        case 5u: { tint = 0.5 + 0.5 * cos(vec3f(0.0, 4.19, 2.09) + length(p + eye) * 18.0); }
        case 6u: {
            let wave = sin(uv.x * 44.0 + 1.6 * sin(uv.y * 15.0 + input.time));
            let fire = smoothstep(0.55, 0.8, uv.y + 0.24 * wave);
            tint = vec3f(1.0, fire * 0.52, 0.01);
            strength = fire;
        }
        case 7u: {
            let bolt = abs(p.x + 0.45 * p.y + 0.085 * sin(uv.y * 30.0) + 0.024 * sin(uv.y * 128.0));
            tint = vec3f(0.35, 0.65, 1.0);
            strength = 1.6 * exp(-bolt * 60.0);
        }
        case 8u: {
            let grid = vec2f(1.0, 1.732);
            let a = uv * 14.0 % grid - grid * 0.5;
            let b = (uv * 14.0 + grid * 0.5) % grid - grid * 0.5;
            let h = abs(select(a, b, dot(a, a) > dot(b, b)));
            strength *= 0.25 + smoothstep(0.42, 0.48, max(h.x, dot(h, vec2f(0.5, 0.866))));
        }
        case 9u: {
            let line = abs(p.x + 0.28 * p.y - 0.17);
            strength = select(0.0, 0.9, line < 0.046 || (line > 0.062 && line < 0.084));
            tint = select(vec3f(1.0), vec3f(0.95, 0.04, 0.02), line < 0.046);
        }
        case 10u: {
            let stripe = sin(uv.y * 52.0 + 4.0 * sin(uv.x * 7.0) + sin(uv.x * 22.0));
            strength *= smoothstep(0.3, 0.8, stripe);
            tint = vec3f(1.0, 0.38, 0.03);
        }
        case 11u: {
            let block = fleck(floor(uv * 9.0)) + 0.3 * seed;
            tint = mix(vec3f(0.12, 0.23, 0.11), vec3f(0.68, 0.75, 0.4), step(0.6, block));
            strength *= step(0.36, block);
        }
        case 12u: {
            let trail = fract(uv.y - input.time * 0.4 + fleck(vec2f(cell.x, 0.0)));
            strength = pow(trail, 4.0) * step(0.35, seed) * step(fract(uv.x * 32.0), 0.65);
            tint = vec3f(0.05, 1.0, 0.27);
        }
        case 13u: {
            let star = abs(fract(uv * 32.0) - 0.5);
            strength = spark * max(0.0, 1.0 - min(star.x, star.y) * 9.0) * 2.0;
            tint = vec3f(1.0, 0.92, 0.7);
        }
        case 14u: {
            let row = uv * vec2f(13.0, 20.0);
            let arch = fract(row.x + 0.5 * floor(row.y)) - 0.5;
            strength *= 0.22 + smoothstep(0.7, 0.98, fract(row.y) + arch * arch * 2.0);
            tint = mix(spectrum, vec3f(0.04, 0.9, 0.66), 0.6);
        }
        default: { strength *= (floor(uv.x * 12.0) + floor(uv.y * 12.0)) % 2.0; }
    }
    let shine = tint * strength;
    s.base = vec4f(mix(paper.base.rgb, shine, 0.26 * min(strength, 1.0)), paper.base.a);
    s.emission += shine * (0.38 + 0.36 * sheen);
    s.metallic = mix(paper.metallic, 0.55, min(strength, 1.0));
    s.roughness = mix(paper.roughness, 0.18, min(strength, 1.0));
    return s;
}
