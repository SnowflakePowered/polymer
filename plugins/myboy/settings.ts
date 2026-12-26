import type { ConfigurationLayoutOption, UserConfiguration } from "polymer:api";

export type Options = Record<string, Record<string, boolean | number | string | null>>;
type ConfigurationOption = Extract<ConfigurationLayoutOption, { type: string }>;
export type ConfigurationGroup = Readonly<{ key: string, title: string, options: readonly ConfigurationOption[] }>;

export const GROUPS: readonly ConfigurationGroup[] = [
    {
        key: "video",
        title: "Video",
        options: [
            { key: "linear_filtering", title: "Linear Filtering", type: "bool", default: false },
            { key: "auto_frameskip", title: "Automatic Frameskip", type: "bool", default: false },
        ],
    },
    {
        key: "audio",
        title: "Audio",
        options: [
            { key: "audio_backend", title: "Audio Backend", type: "select", default: "aaudio", choices: [
                { key: "aaudio", label: "AAudio" },
                { key: "opensles", label: "OpenSL ES" },
            ] },
            { key: "audio_volume", title: "Volume", type: "float", default: 1, min: 0, max: 1 },
            { key: "audio_latency", title: "Latency (ms)", type: "int", default: 60, min: 20, max: 200 },
            { key: "audio_rate_control", title: "Rate Control", type: "bool", default: true },
        ],
    },
    {
        key: "emulation",
        title: "Emulation",
        options: [
            { key: "run_ahead_frames", title: "Run-Ahead Frames", type: "int", default: 0, min: 0, max: 4 },
            { key: "rumble_on", title: "Rumble", type: "bool", default: true },
            { key: "prefer_sgb", title: "Super Game Boy Mode", type: "bool", default: true },
            { key: "gb_palette", title: "Game Boy Palette", type: "select", default: "default", choices: [
                { key: "default", label: "Default" },
                { key: "dmg", label: "Original Game Boy" },
                { key: "grayscale", label: "Grayscale" },
                { key: "brown", label: "Brown" },
                { key: "dark_brown", label: "Dark Brown" },
                { key: "red", label: "Red" },
                { key: "green", label: "Green" },
                { key: "dark_green", label: "Dark Green" },
                { key: "blue", label: "Blue" },
                { key: "dark_blue", label: "Dark Blue" },
                { key: "orange", label: "Orange" },
                { key: "yellow", label: "Yellow" },
                { key: "pastel_mix", label: "Pastel Mix" },
                { key: "inverted", label: "Inverted" },
            ] },
            { key: "gb_use_colorization_palette", title: "Game Boy Color Palettes for Game Boy Games", type: "bool", default: true },
        ],
    },
];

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
