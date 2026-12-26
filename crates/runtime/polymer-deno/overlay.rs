use super::PolymerHost;
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// A theme's look for host-drawn prompts. Colors are `#rrggbb` or `#rrggbbaa`; unset fields keep the host defaults.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStyle {
    pub scrim: Option<String>,
    pub surface: Option<String>,
    pub footer: Option<String>,
    pub border: Option<String>,
    pub border_width: Option<f32>,
    pub divider: Option<String>,
    pub shadow: Option<String>,
    pub rounding: Option<f32>,
    pub padding: Option<f32>,
    pub width: Option<f32>,
    #[serde(default)]
    pub title: OverlayText,
    #[serde(default)]
    pub body: OverlayText,
    pub align: Option<OverlayAlign>,
    pub title_underline: Option<bool>,
    pub accent: Option<String>,
    pub selection: Option<String>,
    pub selection_text: Option<String>,
    #[serde(default)]
    pub button: OverlayButton,
    #[serde(default)]
    pub primary: OverlayButton,
    pub focus_ring: Option<String>,
    pub button_rounding: Option<f32>,
    pub buttons: Option<OverlayButtons>,
    pub button_order: Option<OverlayButtonOrder>,
    pub glass: Option<OverlayGlass>,
    #[serde(default)]
    pub choice: OverlayChoice,
}

/// The rows of a prompt that offers choices, such as the theme picker.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayChoice {
    pub rounding: Option<f32>,
    pub marker: Option<bool>,
    pub badge: Option<String>,
    pub hover: Option<String>,
    pub glow: Option<String>,
    pub height: Option<f32>,
}

/// Native Liquid Glass under a prompt element, where the host can draw it.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayGlass {
    pub style: Option<OverlayGlassStyle>,
    pub tint: Option<String>,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayGlassStyle {
    Regular,
    Clear,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayText {
    /// The font file's bytes; the JS facade fetches the URL the theme gave.
    #[serde(skip)]
    pub font: Vec<u8>,
    pub size: Option<f32>,
    pub color: Option<String>,
    pub uppercase: Option<bool>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayButton {
    pub fill: Option<String>,
    pub text: Option<String>,
    pub stroke: Option<String>,
    pub focus_fill: Option<String>,
    pub focus_text: Option<String>,
    pub gloss: Option<String>,
    pub glow: Option<String>,
    pub strong: Option<bool>,
    pub glass: Option<OverlayGlass>,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayAlign {
    Start,
    Center,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayButtons {
    Inset,
    Bar,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayButtonOrder {
    ConfirmFirst,
    CancelFirst,
}

/// A request from the theme to the shell window, for themes that draw their own title bar.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowControl {
    Minimize,
    ToggleMaximize,
    Close,
    /// Moves the window with the pressed mouse button, for title bars the theme draws.
    Drag,
}

#[op2]
pub(super) async fn op_window_control(
    state: Rc<RefCell<OpState>>,
    #[serde] control: WindowControl,
) -> Result<(), JsErrorBox> {
    let host = state.borrow().borrow::<Arc<dyn PolymerHost>>().clone();
    host.control_window(control)
        .await
        .map_err(JsErrorBox::generic)
}

#[op2]
pub(super) async fn op_chrome_set_style(
    state: Rc<RefCell<OpState>>,
    #[serde] mut style: OverlayStyle,
    #[buffer(copy)] title_font: Vec<u8>,
    #[buffer(copy)] body_font: Vec<u8>,
) -> Result<(), JsErrorBox> {
    style.title.font = title_font;
    style.body.font = body_font;
    let host = state.borrow().borrow::<Arc<dyn PolymerHost>>().clone();
    host.set_overlay_style(style)
        .await
        .map_err(JsErrorBox::generic)
}
