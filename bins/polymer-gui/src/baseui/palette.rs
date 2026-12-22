use eframe::egui::Color32;

/// The base UI's colors and shapes.
pub(super) struct Palette {
    /// Behind every page.
    pub background: Color32,
    pub accent: Color32,
    /// Cards and their focused fill.
    pub surface: Color32,
    pub surface_focused: Color32,
    /// A theme card's initial.
    pub badge: Color32,
    pub outline: Color32,
    /// The line under the tab bar.
    pub divider: Color32,
    pub focus: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub text_muted: Color32,
    pub tab_active: Color32,
    pub tab_hover: Color32,
    /// The width of the accent line under the active tab.
    pub tab_underline: f32,
    pub card_rounding: f32,
    pub badge_rounding: f32,
    pub tab_rounding: f32,
}

impl Palette {
    /// Translucent tints over the window backdrop the desktop draws behind the base UI.
    #[cfg(not(target_os = "android"))]
    pub const CURRENT: Self = Self {
        background: Color32::TRANSPARENT,
        accent: Color32::from_rgb(120, 170, 255),
        surface: Color32::from_rgba_premultiplied(16, 16, 16, 16),
        surface_focused: Color32::from_rgba_premultiplied(28, 28, 28, 28),
        badge: Color32::from_rgba_premultiplied(42, 60, 89, 89),
        outline: Color32::from_rgba_premultiplied(24, 24, 24, 24),
        divider: Color32::from_rgba_premultiplied(30, 30, 30, 30),
        focus: Color32::WHITE,
        text: Color32::WHITE,
        text_secondary: Color32::from_rgba_premultiplied(190, 190, 190, 190),
        text_tertiary: Color32::from_rgba_premultiplied(150, 150, 150, 150),
        text_muted: Color32::from_rgba_premultiplied(130, 130, 130, 130),
        tab_active: Color32::from_rgba_premultiplied(10, 10, 10, 10),
        tab_hover: Color32::from_rgba_premultiplied(200, 200, 200, 200),
        tab_underline: 2.5,
        card_rounding: 10.0,
        badge_rounding: 12.0,
        tab_rounding: 0.0,
    };

    /// Material 3 Expressive's dark baseline scheme, since Android draws no backdrop.
    #[cfg(target_os = "android")]
    pub const CURRENT: Self = Self {
        background: Color32::from_rgb(0x14, 0x12, 0x18),
        accent: Color32::from_rgb(0xD0, 0xBC, 0xFF),
        surface: Color32::from_rgb(0x21, 0x1F, 0x26),
        surface_focused: Color32::from_rgb(0x4A, 0x44, 0x58),
        badge: Color32::from_rgb(0x4F, 0x37, 0x8B),
        outline: Color32::TRANSPARENT,
        divider: Color32::from_rgb(0x49, 0x45, 0x4F),
        focus: Color32::from_rgb(0xE8, 0xDE, 0xF8),
        text: Color32::from_rgb(0xE6, 0xE0, 0xE9),
        text_secondary: Color32::from_rgb(0xCA, 0xC4, 0xD0),
        text_tertiary: Color32::from_rgb(0xCA, 0xC4, 0xD0),
        text_muted: Color32::from_rgb(0x93, 0x8F, 0x99),
        tab_active: Color32::from_rgb(0x4A, 0x44, 0x58),
        tab_hover: Color32::from_rgb(0xE6, 0xE0, 0xE9),
        tab_underline: 0.0,
        card_rounding: 24.0,
        badge_rounding: 16.0,
        tab_rounding: 20.0,
    };
}
