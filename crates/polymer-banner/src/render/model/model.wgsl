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
};

struct Material {
    base_color: vec4<f32>,
    factors: vec4<f32>,
    finish: vec4<f32>,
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

const DISC_HOLE: f32 = 0.05;
const DISC_LABEL: f32 = 0.35;
const DISC_EDGE: f32 = 0.45;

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

fn tonemap(color: vec3<f32>) -> vec3<f32> {
    let mapped = clamp((color * (2.51 * color + 0.03)) / (color * (2.43 * color + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    return pow(mapped, vec3<f32>(1.0 / 2.2));
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let finish = material.finish.x;
    let centered = input.uv - vec2<f32>(0.5);
    let radius = length(centered);
    let scan = material.finish.w > 0.5;
    let artwork_radius = select(DISC_LABEL, DISC_EDGE, scan);
    let artwork_uv = select(input.uv, centered / artwork_radius * 0.5 + vec2<f32>(0.5), finish > 1.5);
    let sampled_base = textureSample(base_color_texture, texture_sampler, artwork_uv) * material.base_color;
    let orm = textureSample(metallic_roughness_texture, texture_sampler, input.uv);
    var base = sampled_base;
    var metallic = clamp(orm.b * material.factors.x, 0.0, 1.0);
    var roughness = clamp(orm.g * material.factors.y, 0.04, 1.0);
    var grating_mask = 0.0;
    if (finish > 1.5 && (radius > DISC_EDGE || radius < DISC_HOLE * 0.5)) {
        discard;
    }
    let alpha_mode = material.finish.y;
    if (alpha_mode > 0.5 && alpha_mode < 1.5 && sampled_base.a < material.finish.z) {
        discard;
    }
    let coverage = select(1.0, sampled_base.a, alpha_mode > 1.5);
    if (finish > 0.5) {
        let artwork = finish > 1.5 && radius >= DISC_HOLE && radius < artwork_radius;
        base = select(vec4<f32>(0.8, 0.8, 0.8, 1.0), sampled_base, artwork);
        metallic = select(1.0, select(0.0, 0.15, scan), artwork);
        roughness = select(0.1, select(0.8, 0.45, scan), artwork);
        grating_mask = select(1.0, select(0.2, 0.1, scan), artwork);
    }
    let occlusion = mix(1.0, textureSample(occlusion_texture, texture_sampler, input.uv).r, material.factors.w);
    let geometric = normalize(input.normal);
    let tangent = normalize(input.tangent.xyz - geometric * dot(geometric, input.tangent.xyz));
    let bitangent = cross(geometric, tangent) * input.tangent.w;
    let sampled = textureSample(normal_texture, texture_sampler, input.uv).xyz * 2.0 - 1.0;
    let scaled = vec3<f32>(sampled.xy * material.factors.z, sampled.z);
    let n = normalize(mat3x3<f32>(tangent, bitangent, geometric) * scaled);
    let v = normalize(globals.eye.xyz - input.world);
    let alpha = roughness * roughness;
    let diffuse = base.rgb * (1.0 - metallic);
    let f0 = mix(vec3<f32>(0.04), base.rgb, metallic);
    let n_dot_v = max(dot(n, v), 1e-4);
    var color = direct(n, v, normalize(globals.key_direction.xyz), globals.key_color.rgb, diffuse, f0, alpha);
    color += direct(n, v, normalize(globals.fill_direction.xyz), globals.fill_color.rgb, diffuse, f0, alpha);
    let brdf = environment_brdf(n_dot_v, roughness);
    let irradiance = environment(n, 1.0);
    let radiance = environment(reflect(-v, n), roughness);
    color += (diffuse * irradiance + radiance * (f0 * brdf.x + brdf.y)) * occlusion;
    if (grating_mask > 0.0) {
        let across = normalize(tangent * centered.x + bitangent * centered.y + geometric * 1e-4);
        let along = cross(geometric, across);
        let light = normalize(mix(normalize(globals.key_direction.xyz), v, 0.35));
        color += grating(geometric, v, light, across, along) * grating_mask;
    }
    return vec4<f32>(tonemap(color) * coverage, coverage);
}
