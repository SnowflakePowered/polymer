fn coating(input: FinishInput) -> Surface {
    var s = sample_surface(input, input.uv);
    s.occlusion = textureSample(metallic_roughness_texture, texture_sampler, input.uv).r;
    let edge = 1.0 - clamp(dot(input.geometric, input.view), 0.0, 1.0);
    let sheen = material.params.x * pow(edge, 4.0) * (1.0 - s.metallic);
    s.base = vec4<f32>((s.base.rgb + sheen) * s.occlusion, 1.0);
    return s;
}
