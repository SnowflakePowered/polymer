fn coating(input: FinishInput) -> Surface {
    var s = shell_maps(input);
    let pad = smoothstep(0.12, 0.46, s.metallic);
    let grain = clamp(s.base.r / 0.28, 0.7, 1.12);
    s.base = vec4<f32>(mix(s.base.rgb, vec3<f32>(0.96, 0.56, 0.12) * grain, pad), 1.0);
    s.metallic = mix(s.metallic, 0.82, pad);
    s.roughness = mix(s.roughness, 0.32, pad);
    s.emission += s.base.rgb * (0.28 * pad * s.occlusion);
    return s;
}
