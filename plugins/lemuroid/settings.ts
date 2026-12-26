import type { ConfigurationLayoutOption, UserConfiguration } from "polymer:api";

export type Options = Record<string, Record<string, boolean | number | string | null>>;
type ConfigurationOption = Extract<ConfigurationLayoutOption, { type: string }>;
export type ConfigurationGroup = Readonly<{ key: string, title: string, options: readonly ConfigurationOption[] }>;

export const GENERAL: ConfigurationGroup = {
    key: "general",
    title: "General",
    options: [
        { key: "low_latency_audio", title: "Low-Latency Audio", type: "bool", default: false },
        { key: "enable_rumble", title: "Rumble", type: "bool", default: false },
    ],
};

/** The options of the cores Lemuroid ships, by its name for the system and then by core. */
export const CORE_OPTIONS: Readonly<Record<string, Readonly<Record<string, readonly ConfigurationOption[]>>>> = {
    atari2600: {
        stella: [
            { key: "stella_crop_hoverscan", title: "Crop Horizontal Overscan", type: "bool", default: false },
        ],
    },
    lynx: {
        handy: [
            { key: "handy_rot", title: "Display Rotation", type: "select", default: "None", choices: [
                { key: "None", label: "Off" },
                { key: "90", label: "90°" },
                { key: "270", label: "270°" },
            ] },
        ],
    },
    gb: {
        gambatte: [
            { key: "gambatte_mix_frames", title: "Frame Blending", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "mix", label: "Simple" },
                { key: "lcd_ghosting", label: "LCD Ghosting" },
                { key: "lcd_ghosting_fast", label: "LCD Ghosting (Fast)" },
            ] },
        ],
    },
    gbc: {
        gambatte: [
            { key: "gambatte_mix_frames", title: "Frame Blending", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "mix", label: "Simple" },
                { key: "lcd_ghosting", label: "LCD Ghosting" },
                { key: "lcd_ghosting_fast", label: "LCD Ghosting (Fast)" },
            ] },
            { key: "gambatte_gbc_color_correction", title: "Color Correction", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "always", label: "On" },
            ] },
        ],
    },
    gba: {
        mgba: [
            { key: "mgba_color_correction", title: "Color Correction", type: "select", default: "OFF", choices: [
                { key: "OFF", label: "Off" },
                { key: "GBA", label: "Game Boy Advance" },
            ] },
            { key: "mgba_interframe_blending", title: "Frame Blending", type: "select", default: "OFF", choices: [
                { key: "OFF", label: "Off" },
                { key: "mix", label: "Simple" },
                { key: "lcd_ghosting", label: "LCD Ghosting" },
                { key: "lcd_ghosting_fast", label: "LCD Ghosting (Fast)" },
            ] },
            { key: "mgba_frameskip", title: "Frameskip", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "auto", label: "Automatic" },
            ] },
        ],
    },
    n64: {
        mupen64plus_next_gles3: [
            { key: "mupen64plus_43screensize", title: "Resolution", type: "select", default: "320x240", choices: [
                { key: "320x240", label: "1x (320×240)" },
                { key: "640x480", label: "2x (640×480)" },
                { key: "960x720", label: "3x (960×720)" },
                { key: "1280x960", label: "4x (1280×960)" },
            ] },
            { key: "mupen64plus_bilinearmode", title: "Bilinear Filtering", type: "select", default: "standard", choices: [
                { key: "standard", label: "Standard" },
                { key: "3point", label: "3-Point" },
            ] },
            { key: "mupen64plus_cpucore", title: "CPU Core", type: "select", default: "dynamic_recompiler", choices: [
                { key: "dynamic_recompiler", label: "Dynamic Recompiler" },
                { key: "cached_interpreter", label: "Cached Interpreter" },
                { key: "pure_interpreter", label: "Pure Interpreter" },
            ] },
            { key: "mupen64plus_pak1", title: "Controller Pak", type: "select", default: "memory", choices: [
                { key: "memory", label: "Memory" },
                { key: "rumble", label: "Rumble" },
                { key: "none", label: "None" },
            ] },
        ],
    },
    nds: {
        melonds: [
            { key: "melonds_screen_layout1", title: "Screen Layout", type: "select", default: "top-bottom", choices: [
                { key: "top-bottom", label: "Top and Bottom" },
                { key: "left-right", label: "Left and Right" },
            ] },
            { key: "melonds_threaded_renderer", title: "Threaded Renderer", type: "bool", default: true },
        ],
        desmume: [
            { key: "desmume_screens_layout", title: "Screen Layout", type: "select", default: "top/bottom", choices: [
                { key: "top/bottom", label: "Top and Bottom" },
                { key: "left/right", label: "Left and Right" },
            ] },
            { key: "desmume_frameskip", title: "Frameskip", type: "select", default: "1", choices: [
                { key: "0", label: "0" },
                { key: "1", label: "1" },
                { key: "2", label: "2" },
                { key: "3", label: "3" },
                { key: "4", label: "4" },
            ] },
        ],
    },
    nes: {
        fceumm: [
            { key: "fceumm_overscan_h", title: "Crop Horizontal Overscan", type: "bool", default: false },
            { key: "fceumm_overscan_v", title: "Crop Vertical Overscan", type: "bool", default: true },
            { key: "fceumm_nospritelimit", title: "No Sprite Limit", type: "bool", default: false },
        ],
    },
    sms: {
        genesis_plus_gx: [
            { key: "genesis_plus_gx_overscan", title: "Borders", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "top/bottom", label: "Top and Bottom" },
                { key: "left/right", label: "Left and Right" },
                { key: "full", label: "Full" },
            ] },
            { key: "genesis_plus_gx_no_sprite_limit", title: "No Sprite Limit", type: "bool", default: false },
        ],
    },
    gg: {
        genesis_plus_gx: [
            { key: "genesis_plus_gx_no_sprite_limit", title: "No Sprite Limit", type: "bool", default: false },
        ],
    },
    md: {
        genesis_plus_gx: [
            { key: "genesis_plus_gx_overscan", title: "Borders", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "top/bottom", label: "Top and Bottom" },
                { key: "left/right", label: "Left and Right" },
                { key: "full", label: "Full" },
            ] },
            { key: "genesis_plus_gx_no_sprite_limit", title: "No Sprite Limit", type: "bool", default: false },
        ],
    },
    scd: {
        genesis_plus_gx: [
            { key: "genesis_plus_gx_overscan", title: "Borders", type: "select", default: "disabled", choices: [
                { key: "disabled", label: "Off" },
                { key: "top/bottom", label: "Top and Bottom" },
                { key: "left/right", label: "Left and Right" },
                { key: "full", label: "Full" },
            ] },
            { key: "genesis_plus_gx_no_sprite_limit", title: "No Sprite Limit", type: "bool", default: false },
        ],
    },
    psx: {
        pcsx_rearmed: [
            { key: "pcsx_rearmed_drc", title: "Dynamic Recompiler", type: "bool", default: false },
        ],
    },
    psp: {
        ppsspp: [
            { key: "ppsspp_internal_resolution", title: "Resolution", type: "select", default: "480x272", choices: [
                { key: "480x272", label: "1x (480×272)" },
                { key: "960x544", label: "2x (960×544)" },
                { key: "1440x816", label: "3x (1440×816)" },
                { key: "1920x1088", label: "4x (1920×1088)" },
                { key: "2400x1360", label: "5x (2400×1360)" },
            ] },
            { key: "ppsspp_auto_frameskip", title: "Automatic Frameskip", type: "bool", default: false },
            { key: "ppsspp_cpu_core", title: "CPU Core", type: "select", default: "JIT", choices: [
                { key: "JIT", label: "JIT" },
                { key: "IR JIT", label: "IR JIT" },
                { key: "Interpreter", label: "Interpreter" },
            ] },
        ],
    },
};

/** Each group is a section of `config/runtime.toml` and each of its options one of that section's. */
export class Settings {
    static values(groups: readonly ConfigurationGroup[], configuration?: UserConfiguration): UserConfiguration {
        return Object.fromEntries(groups.map(group => [group.key, Object.fromEntries(group.options.map(option => [
            option.key, Settings.value(option, configuration?.[group.key]?.[option.key]),
        ]))]));
    }

    static apply(options: Options, groups: readonly ConfigurationGroup[], configuration?: UserConfiguration): void {
        for (const [section, values] of Object.entries(Settings.values(groups, configuration))) {
            for (const [key, value] of Object.entries(values)) options[section][key] = value;
        }
    }

    private static value(option: ConfigurationOption, value: unknown): boolean | number | string | null {
        if (option.choices) return option.choices.find(choice => choice.key === value)?.key ?? option.default;
        if (typeof value === "number" && option.min !== undefined && option.max !== undefined) {
            return Math.min(option.max, Math.max(option.min, option.type === "int" ? Math.round(value) : value));
        }
        return typeof value === typeof option.default ? value as boolean | number | string : option.default;
    }
}
