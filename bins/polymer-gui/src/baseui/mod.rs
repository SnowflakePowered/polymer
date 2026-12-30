#[cfg(target_os = "linux")]
mod bluetooth;
mod navigation;
mod palette;
mod plugin_list;
#[cfg(windows)]
mod setup;
mod theme_picker;
#[cfg(any(windows, target_os = "linux"))]
mod widgets;

#[cfg(target_os = "linux")]
use bluetooth::BluetoothPanel;
#[cfg(windows)]
use setup::BluetoothPanel;
#[cfg(windows)]
pub(crate) use setup::{ElevatedTask, Setup};

use eframe::egui::{self, Align2, Color32, FontId, Frame, Margin, Sense, Stroke, Vec2};
use navigation::{GamepadNavigation, NavAction};
use palette::Palette;
pub(crate) use plugin_list::PluginList;
use polymer_composition::overlay::OverlayStyle;
use polymer_pluginhost::{
    loading::PluginRegistry, runtime::PluginRuntime, theme::ThemePluginInstance,
};
use std::{cell::RefCell, error::Error, rc::Rc};
use theme_picker::ThemePicker;

const WINDOW_SIZE: [f32; 2] = [380.0, 520.0];
const WINDOW_PADDING: f32 = 16.0;
const TAB_HEIGHT: f32 = 32.0;
const ACCENT: Color32 = Palette::CURRENT.accent;

trait BaseUiPage {
    const SIZE: [f32; 2] = WINDOW_SIZE;

    fn busy(&self) -> bool {
        false
    }

    fn show(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, actions: &[NavAction]);
}

struct BaseUiShell<P> {
    page: P,
    gamepads: Option<GamepadNavigation>,
}

impl<P: BaseUiPage + 'static> BaseUiShell<P> {
    fn run(build: impl FnOnce() -> P + 'static) -> Result<(), Box<dyn Error>> {
        eframe::run_native(
            "Polymer",
            Self::window_options(),
            Box::new(move |creation| {
                Self::apply_backdrop(creation);
                Ok(Box::new(Self {
                    page: build(),
                    gamepads: GamepadNavigation::new(),
                }))
            }),
        )
        .map_err(|error| error.to_string().into())
    }

    fn window_options() -> eframe::NativeOptions {
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Polymer")
                .with_app_id("polymer")
                .with_icon(if cfg!(target_os = "macos") {
                    egui::IconData::default()
                } else {
                    eframe::icon_data::from_png_bytes(include_bytes!(
                        "../../../../assets/icons/polymer.png"
                    ))
                    .expect("the application icon is a valid PNG")
                })
                .with_inner_size(P::SIZE)
                .with_resizable(false)
                .with_maximize_button(false)
                .with_transparent(true),
            #[cfg(target_os = "android")]
            event_loop_builder: Some(Box::new(|builder| {
                winit::platform::android::EventLoopBuilderExtAndroid::with_android_app(
                    builder,
                    crate::android::Activity::app(),
                );
            })),
            ..Default::default()
        }
    }

    fn apply_backdrop(creation: &eframe::CreationContext<'_>) {
        #[cfg(windows)]
        if let Err(error) = window_vibrancy::apply_mica(creation, Some(true)) {
            tracing::warn!(%error, "polymer: could not apply the Mica backdrop");
        }
        #[cfg(target_os = "macos")]
        if let Err(error) = window_vibrancy::apply_vibrancy(
            creation,
            window_vibrancy::NSVisualEffectMaterial::HudWindow,
            None,
            None,
        ) {
            tracing::warn!(%error, "polymer: could not apply the window vibrancy");
        }
        creation.egui_ctx.set_visuals(egui::Visuals::dark());
        OverlayStyle::default().install_fonts(&creation.egui_ctx);
    }
}

impl<P: BaseUiPage> eframe::App for BaseUiShell<P> {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Palette::CURRENT.background.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut actions = ctx.input(NavAction::from_keyboard);
        if let Some(gamepads) = &mut self.gamepads {
            actions.extend(gamepads.poll());
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if !self.page.busy() && actions.contains(&NavAction::Cancel) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default()
            .frame(Frame::none().inner_margin(Margin::same(WINDOW_PADDING)))
            .show(ctx, |ui| {
                self.page.show(ctx, ui, &actions);
            });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Themes,
    Plugins,
    #[cfg(any(windows, target_os = "linux"))]
    Bluetooth,
}

impl Tab {
    const ALL: &[Tab] = &[
        Tab::Themes,
        Tab::Plugins,
        #[cfg(any(windows, target_os = "linux"))]
        Tab::Bluetooth,
    ];

    fn title(self) -> &'static str {
        match self {
            Tab::Themes => "Themes",
            Tab::Plugins => "Plugins",
            #[cfg(any(windows, target_os = "linux"))]
            Tab::Bluetooth => "Bluetooth",
        }
    }

    fn shifted(self, offset: isize) -> Self {
        let index = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0) as isize;
        Self::ALL[(index + offset).rem_euclid(Self::ALL.len() as isize) as usize]
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width() / Self::ALL.len() as f32;
        let (strip, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), TAB_HEIGHT), Sense::hover());
        let painter = ui.painter();
        painter.hline(
            strip.x_range(),
            strip.bottom(),
            Stroke::new(1.0_f32, Palette::CURRENT.divider),
        );
        for (index, &tab) in Self::ALL.iter().enumerate() {
            let rect = egui::Rect::from_min_size(
                strip.min + Vec2::new(width * index as f32, 0.0),
                Vec2::new(width, TAB_HEIGHT),
            );
            let response = ui.interact(rect, ui.id().with(tab.title()), Sense::click());
            let active = *self == tab;
            let color = match (active, response.hovered()) {
                (true, _) => Palette::CURRENT.text,
                (false, true) => Palette::CURRENT.tab_hover,
                (false, false) => Palette::CURRENT.text_muted,
            };
            if active {
                ui.painter().rect_filled(
                    rect,
                    Palette::CURRENT.tab_rounding,
                    Palette::CURRENT.tab_active,
                );
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 1.0,
                    Stroke::new(Palette::CURRENT.tab_underline, ACCENT),
                );
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                tab.title(),
                FontId::proportional(14.0),
                color,
            );
            if response.clicked() {
                *self = tab;
            }
        }
    }
}

pub(crate) struct BaseUi {
    tab: Tab,
    registry: PluginRegistry,
    current: String,
    themes: ThemePicker,
    plugins: PluginList,
    chosen: Rc<RefCell<Option<String>>>,
    #[cfg(windows)]
    runtime: tokio::runtime::Handle,
    #[cfg(windows)]
    bluetooth: Option<BluetoothPanel>,
    #[cfg(target_os = "linux")]
    bluetooth: BluetoothPanel,
}

impl BaseUi {
    #[cfg(any(windows, target_os = "linux"))]
    fn card_frame(rounding: f32, margin: Margin) -> Frame {
        Frame::none()
            .fill(Palette::CURRENT.surface)
            .rounding(egui::Rounding::same(rounding))
            .inner_margin(margin)
    }

    #[cfg(not(target_os = "android"))]
    fn relaunch_without(flag: &str) -> Result<(), Box<dyn Error>> {
        std::process::Command::new(std::env::current_exe()?)
            .args(
                std::env::args_os()
                    .skip(1)
                    .filter(|argument| argument != flag),
            )
            .spawn()?;
        Ok(())
    }

    pub(crate) fn has_themes(registry: &PluginRegistry) -> bool {
        !registry.plugins::<dyn ThemePluginInstance>().is_empty()
    }

    pub(crate) fn run(
        runtime: &tokio::runtime::Runtime,
        directories: polymer_library::Directories,
        registry: PluginRegistry,
    ) -> Result<(), Box<dyn Error>> {
        let storage =
            runtime.block_on(polymer_deno::webstorage::LocalStorage::open(&directories))?;
        let current = runtime
            .block_on(storage.get_item(crate::theme::STORAGE_KEY))?
            .unwrap_or_default();
        let chosen = Rc::new(RefCell::new(None));
        let app_chosen = chosen.clone();
        let handle = runtime.handle().clone();
        let plugins = PluginRuntime::new(registry.clone(), directories.clone(), Default::default());
        let packages = plugins.handle().packages();
        #[cfg(target_os = "linux")]
        let bluetooth = BluetoothPanel::new(
            runtime.handle().clone(),
            crate::input::BluetoothAssignment::open(&directories),
        );
        BaseUiShell::run(move || Self {
            tab: if Self::has_themes(&registry) {
                Tab::Themes
            } else {
                Tab::Plugins
            },
            themes: ThemePicker::new(&registry, current.clone()),
            plugins: PluginList::new(packages, handle.clone()),
            registry,
            current,
            chosen: app_chosen,
            #[cfg(windows)]
            runtime: handle,
            #[cfg(windows)]
            bluetooth: None,
            #[cfg(target_os = "linux")]
            bluetooth,
        })?;
        let Some(theme) = chosen.take() else {
            return Ok(());
        };
        runtime.block_on(storage.set_item(crate::theme::STORAGE_KEY, &theme))?;
        #[cfg(target_os = "android")]
        {
            crate::android::Activity::start_shell_on_exit();
            Ok(())
        }
        #[cfg(not(target_os = "android"))]
        Self::relaunch_without("--pick-theme")
    }
}

impl BaseUiPage for BaseUi {
    const SIZE: [f32; 2] = [760.0, 560.0];

    fn busy(&self) -> bool {
        #[cfg(windows)]
        if self.bluetooth.as_ref().is_some_and(BluetoothPanel::busy) {
            return true;
        }
        self.plugins.busy() || (self.tab == Tab::Plugins && !self.plugins.at_start())
    }

    fn show(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, actions: &[NavAction]) {
        let tab = self.tab;
        for action in actions {
            let plugins = self.tab == Tab::Plugins;
            match action {
                NavAction::Left if plugins && !self.plugins.at_start() => {}
                NavAction::Right if plugins => {}
                NavAction::PrevTab | NavAction::Left => self.tab = self.tab.shifted(-1),
                NavAction::NextTab | NavAction::Right => self.tab = self.tab.shifted(1),
                _ => {}
            }
        }
        let actions = if self.tab == tab { actions } else { &[] };
        self.tab.bar(ui);
        ui.add_space(8.0);
        if self.plugins.take_changed() {
            self.themes = ThemePicker::new(&self.registry, self.current.clone());
        }
        if self.tab == Tab::Plugins {
            if !Self::has_themes(&self.registry) {
                ui.label("Install a theme, then choose it under Themes to start Polymer.");
                ui.add_space(8.0);
            }
            self.plugins.show(ui, actions);
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            match self.tab {
                Tab::Themes => {
                    if let Some(theme) = self.themes.show(ui, actions) {
                        *self.chosen.borrow_mut() = Some(theme);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Tab::Plugins => {}
                #[cfg(windows)]
                Tab::Bluetooth => {
                    let runtime = &self.runtime;
                    self.bluetooth
                        .get_or_insert_with(|| BluetoothPanel::new(runtime.clone(), false))
                        .show(ui, actions);
                }
                #[cfg(target_os = "linux")]
                Tab::Bluetooth => self.bluetooth.show(ui, actions),
            }
        });
    }
}
