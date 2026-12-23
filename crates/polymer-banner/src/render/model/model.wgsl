struct Globals {
    view_projection: mat4x4<f32>,
    model: mat4x4<f32>,
    eye: vec4<f32>,
    key_direction: vec4<f32>,
    key_color: vec4<f32>,
    fill_direction: vec4<f32>,
    fill_color: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    object: vec4<f32>,
    time: vec4<f32>,
};

struct Material {
    base_color: vec4<f32>,
    factors: vec4<f32>,
    alpha: vec4<f32>,
    color: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var texture_sampler: sampler;
@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var base_color_texture: texture_2d<f32>;
@group(1) @binding(2) var metallic_roughness_texture: texture_2d<f32>;
@group(1) @binding(3) var normal_texture: texture_2d<f32>;
@group(1) @binding(4) var occlusion_texture: texture_2d<f32>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) object: vec3<f32>,
};

struct FinishInput {
    uv: vec2<f32>,
    world: vec3<f32>,
    object: vec3<f32>,
    up: vec3<f32>,
    view: vec3<f32>,
    geometric: vec3<f32>,
    tangent: vec3<f32>,
    bitangent: vec3<f32>,
    time: f32,
};

struct Surface {
    base: vec4<f32>,
    metallic: f32,
    roughness: f32,
    normal: vec3<f32>,
    occlusion: f32,
    emission: vec3<f32>,
};

const PI: f32 = 3.14159265;

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    let world = globals.model * vec4<f32>(input.position, 1.0);
    output.clip = globals.view_projection * world;
    output.world = world.xyz;
    output.normal = (globals.model * vec4<f32>(input.normal, 0.0)).xyz;
    output.tangent = vec4<f32>((globals.model * vec4<f32>(input.tangent.xyz, 0.0)).xyz, input.tangent.w);
    output.uv = input.uv;
    output.object = (input.position - globals.object.xyz) / max(globals.object.w, 1e-4);
    return output;
}

fn distribution(n_dot_h: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

fn visibility(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let k = alpha * 0.5;
    return 0.25 / ((n_dot_v * (1.0 - k) + k) * (n_dot_l * (1.0 - k) + k));
}

fn direct(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, color: vec3<f32>, diffuse: vec3<f32>, f0: vec3<f32>, alpha: f32) -> vec3<f32> {
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_v = max(dot(n, v), 1e-4);
    let h = normalize(l + v);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    let specular = fresnel * distribution(max(dot(n, h), 0.0), alpha) * visibility(n_dot_v, n_dot_l, alpha);
    return ((1.0 - fresnel) * diffuse / PI + specular) * color * n_dot_l;
}

fn environment(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    let height = direction.y * 0.5 + 0.5;
    let sharp = mix(globals.ground.rgb, globals.sky.rgb, smoothstep(0.45, 0.55, height));
    let soft = mix(globals.ground.rgb, globals.sky.rgb, height);
    let softbox = smoothstep(0.75, 0.95, dot(direction, normalize(vec3<f32>(-0.4, 0.8, 0.45))));
    return mix(sharp + softbox * 3.0, soft, roughness);
}

fn environment_brdf(n_dot_v: f32, roughness: f32) -> vec2<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * n_dot_v)) * r.x + r.y;
    return vec2<f32>(-1.04, 1.04) * a004 + r.zw;
}

fn tonemap(color: vec3<f32>) -> vec3<f32> {
    let mapped = clamp((color * (2.51 * color + 0.03)) / (color * (2.43 * color + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    return pow(mapped, vec3<f32>(1.0 / 2.2));
}

fn sample_surface(input: FinishInput, uv: vec2<f32>) -> Surface {
    var surface: Surface;
    surface.base = textureSample(base_color_texture, texture_sampler, uv) * material.base_color;
    let orm = textureSample(metallic_roughness_texture, texture_sampler, uv);
    surface.metallic = clamp(orm.b * material.factors.x, 0.0, 1.0);
    surface.roughness = clamp(orm.g * material.factors.y, 0.04, 1.0);
    surface.occlusion = mix(1.0, textureSample(occlusion_texture, texture_sampler, uv).r, material.factors.w);
    let sampled = textureSample(normal_texture, texture_sampler, uv).xyz * 2.0 - 1.0;
    let scaled = vec3<f32>(sampled.xy * material.factors.z, sampled.z);
    surface.normal = normalize(mat3x3<f32>(input.tangent, input.bitangent, input.geometric) * scaled);
    surface.emission = vec3<f32>(0.0);
    return surface;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let geometric = normalize(input.normal);
    let tangent = normalize(input.tangent.xyz - geometric * dot(geometric, input.tangent.xyz));
    let rotation = mat3x3<f32>(globals.model[0].xyz, globals.model[1].xyz, globals.model[2].xyz);
    var finish_input: FinishInput;
    finish_input.uv = input.uv;
    finish_input.world = input.world;
    finish_input.object = input.object;
    finish_input.up = normalize(transpose(rotation) * vec3<f32>(0.0, 1.0, 0.0));
    finish_input.view = normalize(globals.eye.xyz - input.world);
    finish_input.geometric = geometric;
    finish_input.tangent = tangent;
    finish_input.bitangent = cross(geometric, tangent) * input.tangent.w;
    finish_input.time = globals.time.x;
    let surface = finish(finish_input);
    let alpha_mode = material.alpha.x;
    if (alpha_mode > 0.5 && alpha_mode < 1.5 && surface.base.a < material.alpha.y) {
        discard;
    }
    let coverage = select(1.0, surface.base.a, alpha_mode > 1.5);
    let n = surface.normal;
    let v = finish_input.view;
    let roughness = clamp(surface.roughness, 0.04, 1.0);
    let alpha = roughness * roughness;
    let diffuse = surface.base.rgb * (1.0 - surface.metallic);
    let f0 = mix(vec3<f32>(0.04), surface.base.rgb, surface.metallic);
    let n_dot_v = max(dot(n, v), 1e-4);
    var color = direct(n, v, normalize(globals.key_direction.xyz), globals.key_color.rgb, diffuse, f0, alpha);
    color += direct(n, v, normalize(globals.fill_direction.xyz), globals.fill_color.rgb, diffuse, f0, alpha);
    let brdf = environment_brdf(n_dot_v, roughness);
    let irradiance = environment(n, 1.0);
    let radiance = environment(reflect(-v, n), roughness);
    color += (diffuse * irradiance + radiance * (f0 * brdf.x + brdf.y)) * surface.occlusion;
    color += surface.emission;
    return vec4<f32>(tonemap(color) * coverage, coverage);
}
