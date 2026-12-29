fn studio(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    let uv = vec2<f32>(atan2(direction.x, -direction.z) / (2.0 * PI), acos(clamp(direction.y, -1.0, 1.0)) / PI);
    let level = clamp(roughness * 8.0, 0.0, 8.0);
    let light = textureSampleLevel(occlusion_texture, texture_sampler, uv, level).rgb;
    return light * (1.0 + 4.0 * smoothstep(0.88, 1.0, min(light.r, min(light.g, light.b))));
}

fn shell_maps(input: FinishInput) -> Surface {
    var s = sample_surface(input, input.uv);
    let orm = textureSampleBias(metallic_roughness_texture, texture_sampler, input.uv, -0.5);
    s.base = textureSampleBias(base_color_texture, texture_sampler, input.uv, -0.5);
    s.occlusion = orm.r;
    s.metallic = orm.b;
    s.roughness = orm.g;
    let xy = (textureSampleBias(normal_texture, texture_sampler, input.uv, -0.65).rg * 2.0 - 1.0);
    let z = sqrt(max(1.0 - dot(xy, xy), 0.0));
    s.normal = normalize(input.tangent * xy.x + input.bitangent * xy.y + input.geometric * z);
    return s;
}

fn finish(input: FinishInput) -> Surface {
    var s = coating(input);
    let n = s.normal;
    let v = input.view;
    let ndv = clamp(dot(n, v), 0.0, 1.0);
    let r = reflect(-v, n);
    let rough = clamp(s.roughness, 0.04, 1.0);
    let metal = s.metallic;
    let f0 = mix(vec3<f32>(0.04), s.base.rgb, metal);
    let brdf = environment_brdf(ndv, rough);
    let reflected = studio(r, rough) - environment(r, rough);
    let diffuse = s.base.rgb * (1.0 - metal);
    let ambient = studio(n, 1.0) - environment(n, 1.0);
    let key = vec3<f32>(-0.315423, 0.814116, -0.487570);
    let spec = direct(n, v, key, vec3<f32>(PI), diffuse, f0, rough * rough);
    let old_key = direct(n, v, normalize(globals.key_direction.xyz), globals.key_color.rgb, diffuse, f0, rough * rough);
    let old_fill = direct(n, v, normalize(globals.fill_direction.xyz), globals.fill_color.rgb, diffuse, f0, rough * rough);
    s.emission += (diffuse * ambient + reflected * (f0 * brdf.x + brdf.y) + spec) * s.occlusion - old_key - old_fill;
    return s;
}
