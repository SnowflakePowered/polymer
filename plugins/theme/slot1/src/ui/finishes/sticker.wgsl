fn coating(input: FinishInput) -> Surface {
    let rect = crops[u32(material.params.w) / 10000u];
    let uv = mix(rect.xy, rect.zw, framed_uv(input.uv));
    let half_pixel = 0.5 / vec2<f32>(textureDimensions(base_color_texture));
    let art = textureSampleBias(base_color_texture, texture_sampler, clamp(uv, half_pixel, 1.0 - half_pixel), -0.65);
    if (art.a < 0.5) { discard; }
    var s: Surface;
    s.base = vec4<f32>(mix(vec3<f32>(0.828, 0.787, 0.692), art.rgb, art.a), 1.0);
    s.roughness = 0.91;
    s.metallic = 0.0;
    s.occlusion = 1.0;
    let p = input.uv * 45.0;
    let grain = vec2<f32>(motion_noise(vec3<f32>(p, 0.0)), motion_noise(vec3<f32>(p, 1.0))) - 0.5;
    s.normal = normalize(input.geometric + 0.048 * (grain.x * input.tangent + grain.y * input.bitangent));
    let ndv = clamp(dot(s.normal, input.view), 0.0, 1.0);
    let coat = 0.35 * (0.04 + 0.96 * pow(1.0 - ndv, 5.0));
    s.base = vec4<f32>(s.base.rgb * (1.0 - coat), 1.0);
    s.emission = studio(reflect(-input.view, s.normal), 0.25) * coat;
    return foil(input, input.uv, s);
}
