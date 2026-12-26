import type { ConfigurationLayoutOption, UserConfiguration } from "polymer:api";

export type Options = Record<string, Record<string, boolean | number | string | null>>;
type ConfigurationOption = Extract<ConfigurationLayoutOption, { type: string }>;
export type ConfigurationGroup = Readonly<{ key: string, title: string, options: readonly ConfigurationOption[] }>;

export const GROUPS: readonly ConfigurationGroup[] = [
    {
        key: "video",
        title: "Video",
        options: [
            { key: "landscape_screen", title: "Scaling", type: "select", default: "always_square", choices: [
                { key: "always_square", label: "Keep Aspect Ratio" },
                { key: "always_stretched", label: "Stretch" },
            ] },
            { key: "linear_filtering", title: "Linear Filtering", type: "bool", default: true },
            { key: "lcd_blur", title: "LCD Ghosting", type: "bool", default: true },
            { key: "color_realistic", title: "Realistic Colors", type: "bool", default: false },
            { key: "palette", title: "Game Boy Palette", type: "select", default: "yellow", choices: [
                { key: "black_and_white", label: "Black and White" },
                { key: "yellow", label: "Yellow" },
                { key: "green", label: "Green" },
            ] },
        ],
    },
    {
        key: "emulation",
        title: "Emulation",
        options: [
            { key: "support_sgb", title: "Super Game Boy Mode", type: "bool", default: true },
            { key: "prefer_cgb", title: "Prefer Game Boy Color over Super Game Boy", type: "bool", default: true },
            { key: "force_dmg", title: "Force Original Game Boy Mode", type: "bool", default: false },
            { key: "vibration_rumble", title: "Rumble", type: "bool", default: true },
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
