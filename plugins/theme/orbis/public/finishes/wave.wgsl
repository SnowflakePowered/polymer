const GRAVITY: f32 = 9.711;
const PATCH_SIZE: f32 = 98.214;
const WIND: f32 = 10.25;
const TIME_STEP: f32 = 0.22;
const EDGE_POWER: f32 = 0.06325;
const CENTER_POWER: f32 = 0.11719;
const DENSITY: vec3<f32> = vec3<f32>(0.12059, 0.13588, 0.26031);
const HALF_VIEW: f32 = 0.05077;
const VITA_ASPECT: f32 = 1.7647;

fn unlit(color: vec3<f32>) -> vec3<f32> {
    let y = clamp(color, vec3<f32>(0.0), vec3<f32>(0.985));
    let a = 2.51 - 2.43 * y;
    let b = 0.03 - 0.59 * y;
    return (sqrt(b * b + 0.56 * a * y) - b) / (2.0 * a);
}

fn swell(at: vec2<f32>, time: f32) -> vec3<f32> {
    let longest = WIND * WIND / GRAVITY;
    var sum = vec3<f32>(0.0);
    for (var n = 1; n <= 3; n++) {
        for (var m = -1; m <= 1; m++) {
            let k = vec2<f32>(f32(n), f32(m)) * 6.2832 / PATCH_SIZE;
            let size = length(k);
            let reach = 1.0 / (size * longest);
            let amplitude = exp(-0.5 * reach * reach) * reach * reach * k.x / size;
            let phase = dot(k, at) + sqrt(GRAVITY * size) * time + fract(sin(f32(n * 7 + m * 3)) * 43.758) * 6.2832;
            sum += amplitude * vec3<f32>(cos(phase), -k * sin(phase));
        }
    }
    return sum;
}

fn finish(input: FinishInput) -> Surface {
    let base = pow(material.color.rgb, vec3<f32>(1.0 / 2.2));
    let fog = material.params.rgb;
    let tall = material.params.w;
    let bright = max(fog.r, max(fog.g, fog.b));
    let edge = mix(fog, vec3<f32>(1.0), 0.86 * smoothstep(0.02, 0.8, bright));
    let time = input.time * TIME_STEP;
    let screen = input.object.xy / HALF_VIEW;
    let across = screen.x * select(1.0, VITA_ASPECT, tall > 1.0);
    let down = 0.5 - 0.5 * screen.y / tall;

    let far = swell(vec2<f32>(across * 13.0, 0.0), time);
    let crest = 0.655 - 0.022 * across + 0.055 * far.x;
    let below = max(down - crest, 0.0);
    let sky = mix(base * 0.64, 1.12 * mix(base, fog, 0.48), smoothstep(0.0, crest, down));

    let near = swell(vec2<f32>(across * 13.0, below * 120.0), time);
    let normal = normalize(vec3<f32>(-near.y * 2.2, 1.0, near.z * 2.2));
    let pitch = 0.08 + 2.6 * below;
    let facing = clamp(dot(normal, vec3<f32>(0.0, sin(pitch), cos(pitch))), 0.0, 1.0);
    let lit = min(edge * pow(1.0 - facing, EDGE_POWER) + base * pow(facing, CENTER_POWER), max(edge, vec3<f32>(bright)));
    let clear = exp(-DENSITY * (1.0 + 11.0 * exp(-below / 0.1) + 30.0 * max(below - 0.2, 0.0)));
    let water = 1.07 * mix(fog, lit, clear * clear * (3.0 - 2.0 * clear));

    let soft = mix(0.018, 0.2, smoothstep(-1.7, 0.2, across + 0.4 * far.x));
    let color = mix(sky, water, smoothstep(-0.004, soft, down - crest));

    var surface: Surface;
    surface.base = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    surface.metallic = 0.0;
    surface.roughness = 1.0;
    surface.normal = input.geometric;
    surface.occlusion = 0.0;
    surface.emission = unlit(pow(color, vec3<f32>(2.2)));
    return surface;
}
