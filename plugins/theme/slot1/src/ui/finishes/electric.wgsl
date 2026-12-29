const ARC_WIDTH: f32 = 0.035;
const ARC_INTENSITY: f32 = 3.5;
const BODY_DARKNESS: f32 = 0.8;

fn coating(input: FinishInput) -> Surface {
    var surface = casing(input);
    let t = input.time;
    let q = input.object * 3.0;
    let n1 = motion_fbm(q + vec3<f32>(0.0, 0.0, t * 0.9));
    let n2 = motion_fbm(q * 1.35 + vec3<f32>(t * 0.7, 0.0, 0.0) + 11.0);
    let arc1 = smoothstep(ARC_WIDTH, 0.0, abs(n1 - 0.5));
    let arc2 = smoothstep(ARC_WIDTH * 0.7, 0.0, abs(n2 - 0.5));
    let flicker = 0.45 + 0.55 * step(0.3, motion_hash(vec3<f32>(floor(t * 14.0), 1.0, 2.0)));
    let arcs = max(arc1, arc2 * 0.8) * flicker;
    let glow = normalize(material.color.rgb + 0.05) * 1.4;
    let color = mix(glow, vec3<f32>(1.0), arcs * arcs);
    surface.base = vec4<f32>(surface.base.rgb * (1.0 - BODY_DARKNESS), 1.0);
    surface.emission = color * arcs * ARC_INTENSITY * surface.occlusion;
    surface.roughness = 0.4;
    return surface;
}
