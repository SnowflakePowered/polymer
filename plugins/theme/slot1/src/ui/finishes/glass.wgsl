fn coating(input: FinishInput) -> Surface {
    var s = shell_maps(input);
    let frosted = material.params.x;
    let tint = material.color.rgb;
    let grain = dot(s.base.rgb, vec3<f32>(0.299, 0.587, 0.114));
    let ao = mix(1.0, s.occlusion, mix(0.6, 1.0, frosted));
    let facing = clamp(dot(s.normal, input.view), 0.0, 1.0);
    let rim = pow(1.0 - facing, mix(3.4, 2.73, frosted));
    let bevel = 1.0 - clamp(dot(input.geometric, input.view), 0.0, 1.0);
    let rough = clamp(s.roughness * mix(0.35, 1.0, frosted), 0.055, 1.0);
    let reflected = studio(reflect(-input.view, s.normal), rough);
    let gleam = smoothstep(0.55, 2.4, max(reflected.r, max(reflected.g, reflected.b)));
    let texture = mix(1.0, grain, mix(0.05, 0.293, frosted));
    let dye = tint * texture * ao;
    let density = mix(0.19, 0.54, frosted) + (1.0 - ao) * 0.42;
    let opacity = mix(density, 0.96, clamp(0.65 * bevel + 0.62 * rim + 0.55 * gleam, 0.0, 1.0));
    s.base = vec4<f32>(dye * mix(0.14, 0.47, frosted), opacity);
    s.emission = dye * (mix(0.035, 0.12, frosted) + rim * mix(0.45, 0.69, frosted));
    s.emission += reflected * (0.04 + 0.28 * rim) * ao;
    s.metallic = 0.0;
    s.roughness = rough;
    s.occlusion = ao;
    return s;
}
