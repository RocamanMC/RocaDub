#![windows_subsystem = "windows"]

mod config;
mod icons;
mod translator;
mod watcher;
mod win_native;

use config::{AppConfig, DubMode, GameProfile, QueueMode};
use eframe::egui::{
    self, Color32, CornerRadius, Frame, Key, Margin, Pos2, Rect, RichText, ScrollArea, Stroke, Vec2,
};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use icons::{paint_icon, IconKind};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use watcher::{DialogueEntry, WatcherEvent, WatcherHandle};
use win_native::{MonitorRect, VoiceInfo};

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

// Paleta Deep Ocean-Teal & Cyan-Emerald (sin tonos grises apagados)
const BG_TOP: Color32 = Color32::from_rgb(8, 22, 34);
const BG_BOTTOM: Color32 = Color32::from_rgb(6, 36, 40);
const CARD_BG: Color32 = Color32::from_rgb(13, 35, 50);
const CARD_BORDER: Color32 = Color32::from_rgb(28, 92, 114);
const CARD_ALT_BG: Color32 = Color32::from_rgb(11, 46, 52);
const CARD_ALT_BORDER: Color32 = Color32::from_rgb(22, 134, 128);
const BTN_BG: Color32 = Color32::from_rgb(18, 52, 72);
const BTN_HOVER: Color32 = Color32::from_rgb(26, 74, 100);
const BTN_BORDER: Color32 = Color32::from_rgb(38, 118, 142);
const CYAN: Color32 = Color32::from_rgb(34, 211, 238);
const EMERALD: Color32 = Color32::from_rgb(16, 214, 148);
const EMERALD_DARK: Color32 = Color32::from_rgb(10, 74, 58);
const DANGER: Color32 = Color32::from_rgb(255, 107, 129);
const DANGER_DARK: Color32 = Color32::from_rgb(86, 26, 42);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const TEXT_MAIN: Color32 = Color32::from_rgb(232, 248, 252);
const TEXT_MUTED: Color32 = Color32::from_rgb(130, 190, 206);

const LANGUAGES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("es", "Español"),
    ("en", "Inglés"),
    ("ja", "Japonés"),
    ("fr", "Francés"),
    ("de", "Alemán"),
    ("it", "Italiano"),
    ("pt", "Portugués"),
    ("ru", "Ruso"),
    ("zh-CN", "Chino"),
    ("ko", "Coreano"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Live,
    Profiles,
    VoiceFilters,
    Hotkeys,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppAction {
    Toggle,
    StopVoice,
    Calibrate,
    TestVoice,
    OpenWindow,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeySlot {
    Toggle,
    Stop,
    Calibrate,
    Test,
}

struct CalibratorState {
    mon: MonitorRect,
    texture: egui::TextureHandle,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,
}

struct RocaDubApp {
    config: AppConfig,
    watcher: WatcherHandle,
    watcher_rx: Receiver<WatcherEvent>,
    action_rx: Receiver<AppAction>,
    _tray: Option<TrayIcon>,
    hotkey_mgr: Option<GlobalHotKeyManager>,
    registered_hotkeys: Vec<HotKey>,
    hotkey_map: Arc<Mutex<HashMap<u32, AppAction>>>,
    voices: Vec<VoiceInfo>,
    logo_tex: Option<egui::TextureHandle>,
    preview_tex: Option<egui::TextureHandle>,
    calibrator: Option<CalibratorState>,
    tab: Tab,
    recording_hotkey: Option<HotkeySlot>,
    history: Vec<DialogueEntry>,
    last_ocr_ms: u64,
    last_scan_ms: u64,
    frames_skipped: u64,
    ocr_runs: u64,
    status_msg: String,
    new_profile_name: String,
    new_ignore_word: String,
    new_glossary_from: String,
    new_glossary_to: String,
    new_char_name: String,
    new_char_voice: String,
    new_char_rate: i32,
    is_speech_paused: bool,
    allow_close: bool,
    is_hidden_to_tray: bool,
}

impl RocaDubApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        let voices = win_native::list_installed_voices();
        install_fonts(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx);

        let (watcher_tx, watcher_rx) = mpsc::channel();
        let (action_tx, action_rx) = mpsc::channel();
        let watcher = WatcherHandle::new(config.clone(), watcher_tx);

        // Bandeja del sistema
        let menu = Menu::new();
        let item_open = MenuItem::new("Abrir RocaDub", true, None);
        let item_toggle = MenuItem::new("Activar / Pausar", true, None);
        let item_stop = MenuItem::new("Parar voz", true, None);
        let item_cal = MenuItem::new("Calibrar subtítulos", true, None);
        let item_quit = MenuItem::new("Salir", true, None);
        let _ = menu.append_items(&[&item_open, &item_toggle, &item_stop, &item_cal, &item_quit]);

        let id_open = item_open.id().clone();
        let id_toggle = item_toggle.id().clone();
        let id_stop = item_stop.id().clone();
        let id_cal = item_cal.id().clone();
        let id_quit = item_quit.id().clone();

        let tray = load_tray_icon().and_then(|icon| {
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("RocaDub · Doblaje en Vivo")
                .with_icon(icon)
                .build()
                .ok()
        });

        let tx_menu = action_tx.clone();
        let ctx_menu = cc.egui_ctx.clone();
        thread::spawn(move || {
            while let Ok(ev) = MenuEvent::receiver().recv() {
                if ev.id == id_open {
                    let _ = tx_menu.send(AppAction::OpenWindow);
                } else if ev.id == id_toggle {
                    let _ = tx_menu.send(AppAction::Toggle);
                } else if ev.id == id_stop {
                    let _ = tx_menu.send(AppAction::StopVoice);
                } else if ev.id == id_cal {
                    let _ = tx_menu.send(AppAction::Calibrate);
                } else if ev.id == id_quit {
                    let _ = tx_menu.send(AppAction::Quit);
                }
                ctx_menu.request_repaint();
            }
        });

        let hotkey_mgr = GlobalHotKeyManager::new().ok();
        let hotkey_map = Arc::new(Mutex::new(HashMap::new()));
        let tx_hk = action_tx.clone();
        let ctx_hk = cc.egui_ctx.clone();
        let map_hk = Arc::clone(&hotkey_map);
        thread::spawn(move || {
            while let Ok(ev) = GlobalHotKeyEvent::receiver().recv() {
                if ev.state == HotKeyState::Pressed {
                    let act = map_hk.lock().ok().and_then(|m| m.get(&ev.id).copied());
                    if let Some(a) = act {
                        let _ = tx_hk.send(a);
                        ctx_hk.request_repaint();
                    }
                }
            }
        });

        let logo_tex = load_logo_texture(&cc.egui_ctx);
        let mut app = Self {
            config,
            watcher,
            watcher_rx,
            action_rx,
            _tray: tray,
            hotkey_mgr,
            registered_hotkeys: Vec::new(),
            hotkey_map,
            voices,
            logo_tex,
            preview_tex: None,
            calibrator: None,
            tab: Tab::Live,
            recording_hotkey: None,
            history: Vec::new(),
            last_ocr_ms: 0,
            last_scan_ms: 0,
            frames_skipped: 0,
            ocr_runs: 0,
            status_msg: "Listo para doblar subtítulos".to_string(),
            new_profile_name: String::new(),
            new_ignore_word: String::new(),
            new_glossary_from: String::new(),
            new_glossary_to: String::new(),
            new_char_name: String::new(),
            new_char_voice: String::new(),
            new_char_rate: 0,
            is_speech_paused: false,
            allow_close: false,
            is_hidden_to_tray: false,
        };
        app.reregister_hotkeys();
        app.watcher.capture_preview_once(cc.egui_ctx.clone());
        app
    }

    fn save_and_sync(&mut self) {
        self.config.save();
        self.watcher.update_config(&self.config);
    }

    fn reregister_hotkeys(&mut self) {
        if let Some(ref mgr) = self.hotkey_mgr {
            for hk in self.registered_hotkeys.drain(..) {
                let _ = mgr.unregister(hk);
            }
        }
        if let Ok(mut m) = self.hotkey_map.lock() {
            m.clear();
        }
        let entries = [
            (self.config.hotkey_toggle.clone(), AppAction::Toggle),
            (self.config.hotkey_stop.clone(), AppAction::StopVoice),
            (self.config.hotkey_calibrate.clone(), AppAction::Calibrate),
            (self.config.hotkey_test.clone(), AppAction::TestVoice),
        ];
        if let Some(ref mgr) = self.hotkey_mgr {
            for (spec, action) in entries {
                if let Some(hk) = parse_hotkey(&spec) {
                    if mgr.register(hk).is_ok() {
                        if let Ok(mut m) = self.hotkey_map.lock() {
                            m.insert(hk.id(), action);
                        }
                        self.registered_hotkeys.push(hk);
                    }
                }
            }
        }
    }

    fn toggle_watcher(&mut self, ctx: &egui::Context) {
        if self.watcher.is_running() {
            self.watcher.stop();
            self.status_msg = "Centinela pausado".to_string();
        } else {
            self.watcher.update_config(&self.config);
            self.watcher.start(ctx.clone());
            self.status_msg = "Escuchando subtítulos en vivo".to_string();
        }
    }

    fn test_voice(&mut self) {
        let mode = self.config.active_profile().mode;
        let (text, voice_id) = match mode {
            DubMode::Translate => (
                "Hola, RocaDub está listo y funcionando sin retraso.".to_string(),
                self.config.voice_translate.clone(),
            ),
            DubMode::Original => (
                "Hello, RocaDub original voice test is working great.".to_string(),
                self.config.voice_original.clone(),
            ),
        };
        let interrupt = self.config.queue_mode == QueueMode::Interrupt;
        win_native::speak(
            text,
            voice_id,
            self.config.volume,
            self.config.speaking_rate,
            interrupt,
        );
        self.status_msg = "Probando voz...".to_string();
    }

    fn start_calibrator(&mut self, ctx: &egui::Context) {
        if let Ok((mon, bgra)) = win_native::capture_current_monitor_bgra() {
            let mut rgba = vec![0u8; (mon.width as usize) * (mon.height as usize) * 4];
            for (src, dst) in bgra.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [mon.width as usize, mon.height as usize],
                &rgba,
            );
            let tex = ctx.load_texture("cal_bg", img, egui::TextureOptions::LINEAR);
            self.calibrator = Some(CalibratorState {
                mon,
                texture: tex,
                drag_start: None,
                drag_current: None,
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
                mon.x as f32,
                mon.y as f32,
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn finish_calibrator(&mut self, norm: Rect, ctx: &egui::Context) {
        if let Some(cal) = self.calibrator.take() {
            let x1 = cal.mon.x + (norm.min.x.clamp(0.0, 1.0) * cal.mon.width as f32) as i32;
            let y1 = cal.mon.y + (norm.min.y.clamp(0.0, 1.0) * cal.mon.height as f32) as i32;
            let x2 = cal.mon.x + (norm.max.x.clamp(0.0, 1.0) * cal.mon.width as f32) as i32;
            let y2 = cal.mon.y + (norm.max.y.clamp(0.0, 1.0) * cal.mon.height as f32) as i32;
            if (x2 - x1).abs() > 20 && (y2 - y1).abs() > 10 {
                self.config.active_profile_mut().subtitle_region =
                    [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)];
                self.save_and_sync();
                self.watcher.capture_preview_once(ctx.clone());
                self.status_msg = format!(
                    "Región calibrada: [{}, {}, {}, {}]",
                    x1.min(x2),
                    y1.min(y2),
                    x1.max(x2),
                    y1.max(y2)
                );
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
    }

    fn handle_hotkey_recording(&mut self, ctx: &egui::Context) {
        let Some(slot) = self.recording_hotkey else {
            return;
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.recording_hotkey = None;
            return;
        }
        let recorded = ctx.input(|i| {
            let mut mods = Vec::new();
            if i.modifiers.ctrl || i.modifiers.command {
                mods.push("ctrl");
            }
            if i.modifiers.alt {
                mods.push("alt");
            }
            if i.modifiers.shift {
                mods.push("shift");
            }
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    ..
                } = ev
                {
                    if let Some(name) = key_to_str(*key) {
                        if mods.is_empty() && !name.starts_with('f') {
                            continue;
                        }
                        let mut parts = mods.clone();
                        parts.push(name);
                        return Some(parts.join("+"));
                    }
                }
            }
            None
        });

        if let Some(spec) = recorded {
            match slot {
                HotkeySlot::Toggle => self.config.hotkey_toggle = spec,
                HotkeySlot::Stop => self.config.hotkey_stop = spec,
                HotkeySlot::Calibrate => self.config.hotkey_calibrate = spec,
                HotkeySlot::Test => self.config.hotkey_test = spec,
            }
            self.recording_hotkey = None;
            self.save_and_sync();
            self.reregister_hotkeys();
            self.status_msg = "Atajo actualizado y registrado en vivo".to_string();
        }
    }

    fn render_header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if let Some(ref tex) = self.logo_tex {
                ui.add(
                    egui::Image::new(tex)
                        .fit_to_exact_size(Vec2::splat(36.0))
                        .corner_radius(CornerRadius::same(8)),
                );
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("RocaDub")
                    .size(21.0)
                    .strong()
                    .color(TEXT_MAIN),
            );
            ui.vertical(|ui| {
                ui.add_space(7.0);
                Frame::NONE
                    .fill(EMERALD_DARK)
                    .stroke(Stroke::new(1.0_f32, EMERALD.linear_multiply(0.55)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(7, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new("v4.0 Rust").size(11.0).strong().color(EMERALD));
                    });
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let pin_fill = if self.config.always_on_top {
                    Color32::from_rgb(18, 62, 74)
                } else {
                    BTN_BG
                };
                let pin_stroke = if self.config.always_on_top {
                    CYAN
                } else {
                    BTN_BORDER
                };
                let pin_btn = ui.add(
                    egui::Button::new(
                        RichText::new(if self.config.always_on_top {
                            "Fijado"
                        } else {
                            "Fijar"
                        })
                        .size(12.0)
                        .color(if self.config.always_on_top {
                            CYAN
                        } else {
                            TEXT_MUTED
                        }),
                    )
                    .fill(pin_fill)
                    .stroke(Stroke::new(1.0, pin_stroke))
                    .corner_radius(CornerRadius::same(7))
                    .min_size(Vec2::new(72.0, 30.0)),
                );
                if pin_btn.clicked() {
                    self.config.always_on_top = !self.config.always_on_top;
                    let level = if self.config.always_on_top {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                    self.save_and_sync();
                }

                // Selector rápido de perfil
                let current_name = self.config.active_profile().name.clone();
                egui::ComboBox::from_id_salt("header_profile_cb")
                    .selected_text(RichText::new(current_name).size(12.0).color(TEXT_MAIN))
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        let mut changed = false;
                        for (i, p) in self.config.profiles.iter().enumerate() {
                            if ui
                                .selectable_value(
                                    &mut self.config.active_profile_index,
                                    i,
                                    &p.name,
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                        if changed {
                            self.save_and_sync();
                            self.watcher.capture_preview_once(ctx.clone());
                        }
                    });
            });
        });
    }

    fn render_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let tabs = [
                (Tab::Live, IconKind::Radio, "En Vivo"),
                (Tab::Profiles, IconKind::Layers, "Perfiles"),
                (Tab::VoiceFilters, IconKind::Sliders, "Voz y Filtros"),
                (Tab::Hotkeys, IconKind::Keyboard, "Atajos"),
            ];
            let tab_w = ((ui.available_width() - 24.0) / 4.0).max(110.0);
            for (t, icon, label) in tabs {
                let active = self.tab == t;
                let fill = if active {
                    Color32::from_rgb(18, 56, 64)
                } else {
                    BTN_BG
                };
                let stroke = if active {
                    Stroke::new(1.0_f32, CYAN.linear_multiply(0.85))
                } else {
                    Stroke::new(1.0_f32, BTN_BORDER)
                };
                let text_col = if active { Color32::WHITE } else { TEXT_MUTED };
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(tab_w, 32.0), egui::Sense::click());
                let bg = if resp.hovered() && !active {
                    BTN_HOVER
                } else {
                    fill
                };
                ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
                ui.painter()
                    .rect_stroke(rect, CornerRadius::same(8), stroke, egui::StrokeKind::Inside);
                let icon_rect = Rect::from_center_size(
                    Pos2::new(rect.min.x + 22.0, rect.center().y),
                    Vec2::splat(16.0),
                );
                paint_icon(
                    ui.painter(),
                    icon_rect,
                    icon,
                    if active { CYAN } else { TEXT_MUTED },
                );
                ui.painter().text(
                    Pos2::new(rect.min.x + 36.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::FontId::proportional(13.0),
                    text_col,
                );
                if resp.clicked() {
                    self.tab = t;
                }
            }
        });
    }

    fn render_live_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let running = self.watcher.is_running();

        // 1. HERO STATUS + BOTONES PRINCIPALES
        Frame::NONE
            .fill(if running { CARD_ALT_BG } else { CARD_BG })
            .stroke(Stroke::new(
                1.0,
                if running { CARD_ALT_BORDER } else { CARD_BORDER },
            ))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let dot_col = if running { EMERALD } else { DANGER };
                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                    ui.painter().circle_filled(dr.center(), 5.0, dot_col);
                    ui.label(
                        RichText::new(if running {
                            "CENTINELA ACTIVO"
                        } else {
                            "PAUSADO"
                        })
                        .size(13.0)
                        .strong()
                        .color(dot_col),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        stat_chip(ui, &format!("Caché: {}", translator::cache_len()), CYAN);
                        stat_chip(ui, &format!("OCR: {} ms", self.last_ocr_ms), EMERALD);
                        stat_chip(ui, &format!("Saltados: {}", self.frames_skipped), Color32::from_rgb(110, 196, 235));
                    });
                });

                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    let btn_w = (ui.available_width() - 32.0) / 5.0;
                    if action_button(
                        ui,
                        Vec2::new(btn_w, 40.0),
                        if running { IconKind::Pause } else { IconKind::Play },
                        if running { "Pausar" } else { "Activar" },
                        if running { DANGER_DARK } else { EMERALD_DARK },
                        if running { DANGER } else { EMERALD },
                        Color32::WHITE,
                    ) {
                        self.is_speech_paused = false;
                        self.toggle_watcher(ctx);
                    }
                    if action_button(
                        ui,
                        Vec2::new(btn_w, 40.0),
                        IconKind::Crop,
                        "Calibrar",
                        BTN_BG,
                        CYAN.linear_multiply(0.75),
                        TEXT_MAIN,
                    ) {
                        self.start_calibrator(ctx);
                    }
                    if action_button(
                        ui,
                        Vec2::new(btn_w, 40.0),
                        if self.is_speech_paused {
                            IconKind::Play
                        } else {
                            IconKind::Pause
                        },
                        if self.is_speech_paused {
                            "Reanudar"
                        } else {
                            "Pausa voz"
                        },
                        if self.is_speech_paused {
                            Color32::from_rgb(56, 42, 16)
                        } else {
                            BTN_BG
                        },
                        if self.is_speech_paused {
                            AMBER
                        } else {
                            BTN_BORDER
                        },
                        if self.is_speech_paused {
                            AMBER
                        } else {
                            TEXT_MAIN
                        },
                    ) {
                        win_native::toggle_pause_speech();
                        self.is_speech_paused = !self.is_speech_paused;
                        self.status_msg = if self.is_speech_paused {
                            "Voz en pausa".to_string()
                        } else {
                            "Voz reanudada".to_string()
                        };
                    }
                    if action_button(
                        ui,
                        Vec2::new(btn_w, 40.0),
                        IconKind::Stop,
                        "Parar",
                        BTN_BG,
                        BTN_BORDER,
                        TEXT_MAIN,
                    ) {
                        win_native::stop_speech();
                        self.is_speech_paused = false;
                        self.status_msg = "Voz detenida".to_string();
                    }
                    if action_button(
                        ui,
                        Vec2::new(btn_w, 40.0),
                        IconKind::Volume,
                        "Probar",
                        BTN_BG,
                        BTN_BORDER,
                        TEXT_MAIN,
                    ) {
                        self.is_speech_paused = false;
                        self.test_voice();
                    }
                });

                ui.add_space(10.0);

                // Controles rápidos: Modo, Cola, Volumen y Velocidad
                ui.horizontal(|ui| {
                    let mut dirty = false;
                    ui.label(RichText::new("Modo:").size(12.0).color(TEXT_MUTED));
                    let mode_label = match self.config.active_profile().mode {
                        DubMode::Translate => "Traducir",
                        DubMode::Original => "Original",
                    };
                    egui::ComboBox::from_id_salt("live_mode_cb")
                        .selected_text(mode_label)
                        .width(92.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.config.active_profile_mut().mode,
                                    DubMode::Translate,
                                    "Traducir",
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                            if ui
                                .selectable_value(
                                    &mut self.config.active_profile_mut().mode,
                                    DubMode::Original,
                                    "Original",
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                        });

                    ui.add_space(6.0);
                    ui.label(RichText::new("Cola:").size(12.0).color(TEXT_MUTED));
                    let q_label = match self.config.queue_mode {
                        QueueMode::Interrupt => "Salto presente",
                        QueueMode::Sequential => "Secuencial",
                    };
                    egui::ComboBox::from_id_salt("live_queue_cb")
                        .selected_text(q_label)
                        .width(108.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.config.queue_mode,
                                    QueueMode::Interrupt,
                                    "Salto presente",
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                            if ui
                                .selectable_value(
                                    &mut self.config.queue_mode,
                                    QueueMode::Sequential,
                                    "Secuencial",
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                        });

                    ui.add_space(6.0);
                    ui.label(RichText::new("Vol:").size(12.0).color(TEXT_MUTED));
                    let mut vol = self.config.volume as f32;
                    if ui
                        .add(
                            egui::Slider::new(&mut vol, 0.0..=100.0)
                                .show_value(false)
                                .trailing_fill(true),
                        )
                        .changed()
                    {
                        self.config.volume = vol as u8;
                        dirty = true;
                    }
                    ui.label(
                        RichText::new(format!("{}%", self.config.volume))
                            .size(11.5)
                            .color(CYAN),
                    );

                    if dirty {
                        self.save_and_sync();
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let mut dirty = false;
                    ui.label(RichText::new("Velocidad:").size(12.0).color(TEXT_MUTED));
                    if ui
                        .add(egui::Slider::new(&mut self.config.speaking_rate, -6..=8))
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.add_space(12.0);
                    if ui
                        .checkbox(&mut self.config.show_overlay, "Overlay HUD")
                        .changed()
                    {
                        dirty = true;
                    }
                    if self.config.show_overlay {
                        if ui
                            .checkbox(&mut self.config.overlay_locked, "Bloquear clics")
                            .changed()
                        {
                            dirty = true;
                        }
                    }
                    if dirty {
                        self.save_and_sync();
                    }
                });
            });

        ui.add_space(10.0);

        // 2. VISTA PREVIA DE LA REGIÓN DE SUBTÍTULOS
        Frame::NONE
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                let r = self.config.active_profile().subtitle_region;
                ui.horizontal(|ui| {
                    let ir = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover()).0;
                    paint_icon(ui.painter(), ir, IconKind::Eye, CYAN);
                    ui.label(
                        RichText::new("ZONA DE SUBTÍTULOS")
                            .size(11.5)
                            .strong()
                            .color(TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new(format!("[{}, {}, {}, {}]", r[0], r[1], r[2], r[3]))
                            .size(11.0)
                            .color(CYAN.linear_multiply(0.85)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Refrescar vista").clicked() {
                            self.watcher.capture_preview_once(ctx.clone());
                        }
                    });
                });
                ui.add_space(6.0);
                if let Some(ref tex) = self.preview_tex {
                    let avail_w = ui.available_width();
                    let size = tex.size_vec2();
                    let scale = (avail_w / size.x.max(1.0)).min(76.0 / size.y.max(1.0)).min(1.0);
                    ui.vertical_centered(|ui| {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(size * scale)
                                .corner_radius(CornerRadius::same(6)),
                        );
                    });
                } else {
                    ui.label(
                        RichText::new("Sin vista previa todavía. Pulsa Calibrar o Refrescar vista.")
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );
                }
            });

        ui.add_space(10.0);

        // 3. HISTORIAL DE DIÁLOGOS EN VIVO
        Frame::NONE
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let ir = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover()).0;
                    paint_icon(ui.painter(), ir, IconKind::Spark, EMERALD);
                    ui.label(
                        RichText::new(format!("HISTORIAL EN VIVO ({})", self.history.len()))
                            .size(11.5)
                            .strong()
                            .color(TEXT_MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Limpiar").clicked() {
                            self.history.clear();
                            self.watcher.clear_memory();
                        }
                    });
                });
                ui.add_space(6.0);

                let scroll_h = (ui.available_height() - 34.0).max(120.0);
                ScrollArea::vertical()
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.history.is_empty() {
                            ui.add_space(18.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(
                                        "Los subtítulos detectados y doblados aparecerán aquí.",
                                    )
                                    .size(12.5)
                                    .color(TEXT_MUTED),
                                );
                            });
                        } else {
                            for entry in self.history.iter().rev() {
                                Frame::NONE
                                    .fill(Color32::from_rgb(15, 25, 34))
                                    .stroke(Stroke::new(
                                        1.0,
                                        Color32::from_rgb(32, 52, 66),
                                    ))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&entry.timestamp)
                                                    .size(10.5)
                                                    .color(TEXT_MUTED),
                                            );
                                            stat_chip(
                                                ui,
                                                &entry.detected_lang.to_uppercase(),
                                                CYAN,
                                            );
                                            if let Some(ref spk) = entry.speaker {
                                                stat_chip(ui, spk, AMBER);
                                            }
                                            stat_chip(
                                                ui,
                                                if entry.from_cache {
                                                    "Caché"
                                                } else {
                                                    &entry.provider
                                                },
                                                EMERALD,
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "OCR {}ms · Tr {}ms",
                                                    entry.ocr_ms, entry.trans_ms
                                                ))
                                                .size(10.5)
                                                .color(TEXT_MUTED),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if mini_icon_btn(ui, IconKind::Copy, "Copiar") {
                                                        if let Ok(mut cb) = arboard::Clipboard::new() {
                                                            let _ = cb.set_text(
                                                                entry.translated.clone(),
                                                            );
                                                        }
                                                    }
                                                    if mini_icon_btn(
                                                        ui,
                                                        IconKind::Volume,
                                                        "Repetir voz",
                                                    ) {
                                                        win_native::speak(
                                                            entry.translated.clone(),
                                                            self.config.voice_translate.clone(),
                                                            self.config.volume,
                                                            self.config.speaking_rate,
                                                            true,
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                        ui.label(
                                            RichText::new(&entry.original)
                                                .size(11.5)
                                                .color(TEXT_MUTED),
                                        );
                                        ui.label(
                                            RichText::new(&entry.translated)
                                                .size(13.5)
                                                .strong()
                                                .color(TEXT_MAIN),
                                        );
                                    });
                                ui.add_space(5.0);
                            }
                        }
                    });
            });
    }

    fn render_profiles_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Frame::NONE
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Perfiles por videojuego")
                        .size(15.0)
                        .strong()
                        .color(TEXT_MAIN),
                );
                ui.label(
                    RichText::new("Cada juego guarda su propia zona de subtítulos, idioma, velocidad de escaneo y cooldown.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_profile_name)
                            .hint_text("Nombre del perfil (ej: Juego, Serie, Vídeo)...")
                            .desired_width(280.0),
                    );
                    if ui.button("Crear perfil").clicked() && !self.new_profile_name.trim().is_empty()
                    {
                        let mut p = GameProfile::default();
                        p.name = self.new_profile_name.trim().to_string();
                        self.config.profiles.push(p);
                        self.config.active_profile_index = self.config.profiles.len() - 1;
                        self.new_profile_name.clear();
                        self.save_and_sync();
                    }
                });

                ui.add_space(10.0);

                let mut to_delete: Option<usize> = None;
                let mut select_idx: Option<usize> = None;
                let active_idx = self.config.active_profile_index;
                let count = self.config.profiles.len();

                for (i, p) in self.config.profiles.iter().enumerate() {
                    let is_active = i == active_idx;
                    Frame::NONE
                        .fill(if is_active { CARD_ALT_BG } else { Color32::from_rgb(16, 25, 34) })
                        .stroke(Stroke::new(1.0, if is_active { EMERALD } else { CARD_BORDER }))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&p.name).size(13.5).strong().color(TEXT_MAIN));
                                ui.label(
                                    RichText::new(format!(
                                        "{} → {}  ·  {:?}",
                                        p.source_lang, p.target_lang, p.subtitle_region
                                    ))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if count > 1 && ui.small_button("Borrar").clicked() {
                                        to_delete = Some(i);
                                    }
                                    if !is_active && ui.small_button("Usar").clicked() {
                                        select_idx = Some(i);
                                    }
                                    if is_active {
                                        stat_chip(ui, "ACTIVO", EMERALD);
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }

                if let Some(idx) = select_idx {
                    self.config.active_profile_index = idx;
                    self.save_and_sync();
                    self.watcher.capture_preview_once(ctx.clone());
                }
                if let Some(idx) = to_delete {
                    self.config.profiles.remove(idx);
                    if self.config.active_profile_index >= self.config.profiles.len() {
                        self.config.active_profile_index = 0;
                    }
                    self.save_and_sync();
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Ajustes del perfil activo")
                        .size(13.5)
                        .strong()
                        .color(CYAN),
                );
                let mut dirty = false;
                let prof = self.config.active_profile_mut();
                ui.horizontal(|ui| {
                    ui.label("Origen:");
                    egui::ComboBox::from_id_salt("prof_sl")
                        .selected_text(lang_label(&prof.source_lang))
                        .show_ui(ui, |ui| {
                            for (code, name) in LANGUAGES {
                                if ui.selectable_value(&mut prof.source_lang, code.to_string(), *name).changed() {
                                    dirty = true;
                                }
                            }
                        });
                    ui.add_space(12.0);
                    ui.label("Destino:");
                    egui::ComboBox::from_id_salt("prof_tl")
                        .selected_text(lang_label(&prof.target_lang))
                        .show_ui(ui, |ui| {
                            for (code, name) in LANGUAGES.iter().filter(|(c, _)| *c != "auto") {
                                if ui.selectable_value(&mut prof.target_lang, code.to_string(), *name).changed() {
                                    dirty = true;
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Intervalo de escaneo (ms):");
                    if ui.add(egui::Slider::new(&mut prof.scan_interval_ms, 60..=500)).changed() {
                        dirty = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Cooldown antirrepetición (s):");
                    if ui.add(egui::Slider::new(&mut prof.cooldown_secs, 2.0..=20.0)).changed() {
                        dirty = true;
                    }
                });
                if dirty {
                    self.save_and_sync();
                }
            });
    }

    fn render_voice_filters_tab(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            Frame::NONE
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    let mut dirty = false;
                    ui.label(RichText::new("Voces nativas de Windows (SAPI5)").size(14.5).strong().color(TEXT_MAIN));
                    ui.add_space(6.0);

                    let tr_name = self.voices.iter().find(|v| v.id == self.config.voice_translate).map(|v| v.name.as_str()).unwrap_or("Predeterminada del sistema");
                    ui.horizontal(|ui| {
                        ui.label("Voz traducción:");
                        egui::ComboBox::from_id_salt("voice_tr_cb")
                            .selected_text(tr_name)
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_value(&mut self.config.voice_translate, String::new(), "Predeterminada del sistema").changed() {
                                    dirty = true;
                                }
                                for v in &self.voices {
                                    if ui.selectable_value(&mut self.config.voice_translate, v.id.clone(), &v.name).changed() {
                                        dirty = true;
                                    }
                                }
                            });
                    });

                    let orig_name = self.voices.iter().find(|v| v.id == self.config.voice_original).map(|v| v.name.as_str()).unwrap_or("Predeterminada del sistema");
                    ui.horizontal(|ui| {
                        ui.label("Voz original:    ");
                        egui::ComboBox::from_id_salt("voice_orig_cb")
                            .selected_text(orig_name)
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_value(&mut self.config.voice_original, String::new(), "Predeterminada del sistema").changed() {
                                    dirty = true;
                                }
                                for v in &self.voices {
                                    if ui.selectable_value(&mut self.config.voice_original, v.id.clone(), &v.name).changed() {
                                        dirty = true;
                                    }
                                }
                            });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut self.config.beep_feedback, "Pitidos al activar / pausar").changed() {
                            dirty = true;
                        }
                        if ui.button("Vaciar caché de traducción").clicked() {
                            translator::clear_cache();
                            self.status_msg = "Caché vaciada".to_string();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Mínimo caracteres:");
                        if ui.add(egui::Slider::new(&mut self.config.min_chars, 2..=15)).changed() {
                            dirty = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Sensibilidad cambio imagen:");
                        if ui.add(egui::Slider::new(&mut self.config.diff_threshold, 0.5..=10.0)).changed() {
                            dirty = true;
                        }
                    });
                    if dirty {
                        self.save_and_sync();
                    }
                });

            ui.add_space(10.0);

            // Detección de personajes
            Frame::NONE
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0_f32, CARD_BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    let mut dirty = false;
                    ui.label(
                        RichText::new("Detección de personajes (Nombre: diálogo)")
                            .size(14.0)
                            .strong()
                            .color(AMBER),
                    );
                    if ui
                        .checkbox(
                            &mut self.config.strip_speaker_prefix,
                            "No leer el nombre del personaje en voz alta (solo cambiar su voz)",
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_char_name)
                                .hint_text("Ej: Roca, Personaje...")
                                .desired_width(130.0),
                        );
                        let sel_voice_name = self
                            .voices
                            .iter()
                            .find(|v| v.id == self.new_char_voice)
                            .map(|v| v.name.as_str())
                            .unwrap_or("Voz por defecto");
                        egui::ComboBox::from_id_salt("char_voice_cb")
                            .selected_text(sel_voice_name)
                            .width(175.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.new_char_voice,
                                    String::new(),
                                    "Voz por defecto",
                                );
                                for v in &self.voices {
                                    ui.selectable_value(
                                        &mut self.new_char_voice,
                                        v.id.clone(),
                                        &v.name,
                                    );
                                }
                            });
                        ui.add(
                            egui::Slider::new(&mut self.new_char_rate, -4..=4)
                                .prefix("vel "),
                        );
                        if ui.button("Añadir").clicked() && !self.new_char_name.trim().is_empty() {
                            self.config.character_voices.push(config::CharacterVoiceRule {
                                name: self.new_char_name.trim().to_string(),
                                voice_id: self.new_char_voice.clone(),
                                rate_offset: self.new_char_rate,
                            });
                            self.new_char_name.clear();
                            self.new_char_rate = 0;
                            dirty = true;
                        }
                    });
                    ui.add_space(6.0);
                    let mut remove_idx = None;
                    for (i, rule) in self.config.character_voices.iter().enumerate() {
                        let vname = self
                            .voices
                            .iter()
                            .find(|v| v.id == rule.voice_id)
                            .map(|v| v.name.as_str())
                            .unwrap_or("Predeterminada");
                        ui.horizontal(|ui| {
                            stat_chip(ui, &rule.name, AMBER);
                            ui.label(
                                RichText::new(format!("{vname} (vel {:+})", rule.rate_offset))
                                    .size(12.0)
                                    .color(TEXT_MAIN),
                            );
                            if ui.small_button("Quitar").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove_idx {
                        self.config.character_voices.remove(i);
                        dirty = true;
                    }
                    if dirty {
                        self.save_and_sync();
                    }
                });

            ui.add_space(10.0);

            // Personalización del Overlay HUD
            Frame::NONE
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0_f32, CARD_BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    let mut dirty = false;
                    ui.label(
                        RichText::new("Overlay HUD flotante")
                            .size(14.0)
                            .strong()
                            .color(CYAN),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut self.config.show_overlay, "Mostrar overlay")
                            .changed()
                        {
                            dirty = true;
                        }
                        if ui
                            .checkbox(
                                &mut self.config.overlay_locked,
                                "Bloquear clics (desmarca para arrastrar)",
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tamaño letra:");
                        if ui
                            .add(egui::Slider::new(&mut self.config.overlay_font_size, 13.0..=34.0))
                            .changed()
                        {
                            dirty = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Opacidad fondo:");
                        let mut op = self.config.overlay_opacity as f32;
                        if ui
                            .add(egui::Slider::new(&mut op, 15.0..=100.0).suffix("%"))
                            .changed()
                        {
                            self.config.overlay_opacity = op as u8;
                            dirty = true;
                        }
                    });
                    if dirty {
                        self.save_and_sync();
                    }
                });

            ui.add_space(10.0);

            // Glosario personalizado
            Frame::NONE
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.label(RichText::new("Glosario personalizado (reemplazos antes de hablar)").size(14.0).strong().color(CYAN));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.new_glossary_from).hint_text("Si dice...").desired_width(140.0));
                        ui.label("→");
                        ui.add(egui::TextEdit::singleline(&mut self.new_glossary_to).hint_text("Pronunciar...").desired_width(140.0));
                        if ui.button("Añadir").clicked() && !self.new_glossary_from.trim().is_empty() {
                            self.config.glossary.push(config::GlossaryRule {
                                from: self.new_glossary_from.trim().to_string(),
                                to: self.new_glossary_to.trim().to_string(),
                            });
                            self.new_glossary_from.clear();
                            self.new_glossary_to.clear();
                            self.save_and_sync();
                        }
                    });
                    ui.add_space(6.0);
                    let mut remove_idx = None;
                    for (i, rule) in self.config.glossary.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}  →  {}", rule.from, rule.to)).color(TEXT_MAIN));
                            if ui.small_button("Quitar").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove_idx {
                        self.config.glossary.remove(i);
                        self.save_and_sync();
                    }
                });

            ui.add_space(10.0);

            // Palabras ignoradas
            Frame::NONE
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.label(RichText::new("Filtro de palabras ignoradas (HUD, FPS, menús)").size(14.0).strong().color(AMBER));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.new_ignore_word).hint_text("Ej: PING, LOADING, PRESS E...").desired_width(220.0));
                        if ui.button("Añadir").clicked() && !self.new_ignore_word.trim().is_empty() {
                            self.config.ignore_keywords.push(self.new_ignore_word.trim().to_string());
                            self.new_ignore_word.clear();
                            self.save_and_sync();
                        }
                    });
                    ui.add_space(6.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, kw) in self.config.ignore_keywords.iter().enumerate() {
                            if ui.button(format!("{kw}  ×")).clicked() {
                                remove_idx = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.config.ignore_keywords.remove(i);
                        self.save_and_sync();
                    }
                });
        });
    }

    fn render_hotkeys_tab(&mut self, ui: &mut egui::Ui) {
        Frame::NONE
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.label(RichText::new("Atajos globales (pulsa para grabar)").size(15.0).strong().color(TEXT_MAIN));
                ui.label(RichText::new("Haz clic en un atajo y pulsa tu combinación de teclas. Esc para cancelar.").size(12.0).color(TEXT_MUTED));
                ui.add_space(12.0);

                let rows = [
                    (HotkeySlot::Toggle, "Activar / Pausar centinela", self.config.hotkey_toggle.clone()),
                    (HotkeySlot::Stop, "Parar / silenciar voz al instante", self.config.hotkey_stop.clone()),
                    (HotkeySlot::Calibrate, "Calibrar zona de subtítulos", self.config.hotkey_calibrate.clone()),
                    (HotkeySlot::Test, "Probar voz activa", self.config.hotkey_test.clone()),
                ];

                for (slot, label, spec) in rows {
                    let is_rec = self.recording_hotkey == Some(slot);
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(260.0, 32.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(RichText::new(label).size(13.0).color(TEXT_MAIN));
                            },
                        );
                        let btn_text = if is_rec {
                            "Pulsa combinación...".to_string()
                        } else {
                            spec.to_uppercase()
                        };
                        let resp = ui.add(
                            egui::Button::new(
                                RichText::new(btn_text)
                                    .size(12.0)
                                    .strong()
                                    .color(if is_rec { AMBER } else { CYAN }),
                            )
                            .fill(if is_rec { Color32::from_rgb(56, 42, 16) } else { BTN_BG })
                            .stroke(Stroke::new(1.0, if is_rec { AMBER } else { BTN_BORDER }))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(165.0, 30.0)),
                        );
                        if resp.clicked() {
                            self.recording_hotkey = Some(slot);
                        }
                    });
                    ui.add_space(8.0);
                }
            });
    }

    fn render_overlay_viewport(&self, ctx: &egui::Context) {
        if !self.config.show_overlay {
            return;
        }
        let latest = self.history.last().cloned();
        let locked = self.config.overlay_locked;
        let font_size = self.config.overlay_font_size.clamp(12.0, 38.0);
        let alpha = ((self.config.overlay_opacity.clamp(15, 100) as f32 / 100.0) * 255.0) as u8;

        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("rocadub_subtitle_overlay"),
            egui::ViewportBuilder::default()
                .with_title("RocaDub Overlay")
                .with_inner_size([740.0, 106.0])
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_mouse_passthrough(locked),
            move |ctx, _| {
                let border_col = if locked {
                    CYAN.linear_multiply(0.55)
                } else {
                    AMBER
                };
                egui::CentralPanel::default()
                    .frame(
                        Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(8, 16, 22, alpha))
                            .stroke(Stroke::new(if locked { 1.0_f32 } else { 1.8_f32 }, border_col))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(14)),
                    )
                    .show(ctx, |ui| {
                        if !locked {
                            let drag_resp = ui.interact(
                                ui.max_rect(),
                                ui.id().with("overlay_drag"),
                                egui::Sense::drag(),
                            );
                            if drag_resp.drag_started() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            }
                        }
                        ui.vertical_centered(|ui| {
                            if let Some(ref e) = latest {
                                if let Some(ref spk) = e.speaker {
                                    ui.label(
                                        RichText::new(spk.to_uppercase())
                                            .size((font_size * 0.56).max(10.5))
                                            .strong()
                                            .color(AMBER),
                                    );
                                }
                                ui.label(
                                    RichText::new(&e.translated)
                                        .size(font_size)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.label(
                                    RichText::new(&e.original)
                                        .size((font_size * 0.58).max(10.5))
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                ui.label(
                                    RichText::new(if locked {
                                        "RocaDub Overlay listo..."
                                    } else {
                                        "Arrastra para mover · Luego activa 'Bloquear clics'"
                                    })
                                    .size(15.0)
                                    .color(if locked { CYAN } else { AMBER }),
                                );
                            }
                        });
                    });
            },
        );
    }
}

impl eframe::App for RocaDubApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_hotkey_recording(ctx);

        while let Ok(action) = self.action_rx.try_recv() {
            match action {
                AppAction::Toggle => self.toggle_watcher(ctx),
                AppAction::StopVoice => {
                    win_native::stop_speech();
                    self.status_msg = "Voz detenida".to_string();
                }
                AppAction::Calibrate => {
                    self.is_hidden_to_tray = false;
                    self.start_calibrator(ctx);
                }
                AppAction::TestVoice => self.test_voice(),
                AppAction::OpenWindow => {
                    self.is_hidden_to_tray = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                AppAction::Quit => {
                    self.watcher.stop();
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.is_hidden_to_tray = true;
            win_native::trim_working_set();
            return;
        }

        while let Ok(ev) = self.watcher_rx.try_recv() {
            match ev {
                WatcherEvent::Dialogue(entry) => {
                    self.status_msg = format!(
                        "Doblado ({}) · {}ms",
                        entry.provider,
                        entry.ocr_ms + entry.trans_ms
                    );
                    self.history.push(entry);
                    if self.history.len() > 150 {
                        self.history.remove(0);
                    }
                }
                WatcherEvent::Preview { rgba, width, height } => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    self.preview_tex =
                        Some(ctx.load_texture("preview_tex", img, egui::TextureOptions::LINEAR));
                }
                WatcherEvent::Stats {
                    scan_ms,
                    ocr_ms,
                    frames_skipped,
                    ocr_runs,
                } => {
                    self.last_scan_ms = scan_ms;
                    if ocr_ms > 0 {
                        self.last_ocr_ms = ocr_ms;
                    }
                    self.frames_skipped = frames_skipped;
                    self.ocr_runs = ocr_runs;
                }
                WatcherEvent::Error(e) => {
                    self.status_msg = format!("Error: {e}");
                }
            }
        }

        self.render_overlay_viewport(ctx);

        // Calibrador a pantalla completa sobre el monitor del cursor
        if self.calibrator.is_some() {
            let mut cancel = false;
            let mut finished_rect: Option<Rect> = None;

            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let screen = ui.max_rect();
                    if let Some(cal) = &mut self.calibrator {
                        ui.painter().image(
                            cal.texture.id(),
                            screen,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::from_gray(135),
                        );

                        let resp = ui.interact(
                            screen,
                            ui.id().with("cal_drag"),
                            egui::Sense::drag().union(egui::Sense::click()),
                        );
                        if resp.secondary_clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                            cancel = true;
                        }
                        if resp.drag_started() {
                            cal.drag_start = resp.interact_pointer_pos();
                            cal.drag_current = cal.drag_start;
                        }
                        if resp.dragged() {
                            cal.drag_current = resp.interact_pointer_pos();
                        }
                        if let (Some(a), Some(b)) = (cal.drag_start, cal.drag_current) {
                            let sel = Rect::from_two_pos(a, b);
                            ui.painter().rect_stroke(
                                sel,
                                0.0,
                                Stroke::new(2.0, CYAN),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().rect_filled(
                                sel,
                                0.0,
                                Color32::from_rgba_unmultiplied(34, 211, 238, 38),
                            );
                            if resp.drag_stopped() {
                                finished_rect = Some(Rect::from_min_max(
                                    Pos2::new(
                                        (sel.min.x - screen.min.x) / screen.width(),
                                        (sel.min.y - screen.min.y) / screen.height(),
                                    ),
                                    Pos2::new(
                                        (sel.max.x - screen.min.x) / screen.width(),
                                        (sel.max.y - screen.min.y) / screen.height(),
                                    ),
                                ));
                            }
                        }

                        let pill = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(490.0, 34.0));
                        ui.painter().rect_filled(
                            pill,
                            CornerRadius::same(8),
                            Color32::from_rgba_unmultiplied(8, 16, 22, 230),
                        );
                        ui.painter().rect_stroke(
                            pill,
                            CornerRadius::same(8),
                            Stroke::new(1.0, CYAN),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(
                            pill.center(),
                            egui::Align2::CENTER_CENTER,
                            "Arrastra sobre los subtítulos  (Esc o Clic derecho para cancelar)",
                            egui::FontId::proportional(13.0),
                            Color32::WHITE,
                        );
                    }
                });

            if cancel {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                self.calibrator = None;
                self.status_msg = "Calibración cancelada".to_string();
            } else if let Some(norm) = finished_rect {
                self.finish_calibrator(norm, ctx);
            }
            return;
        }

        let is_minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if self.is_hidden_to_tray || is_minimized {
            return;
        }

        egui::CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                // Fondo degradado Cyan-Emerald Studio Dark
                let full_rect = ctx.screen_rect();
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(full_rect.left_top(), BG_TOP);
                mesh.colored_vertex(full_rect.right_top(), Color32::from_rgb(13, 24, 34));
                mesh.colored_vertex(full_rect.right_bottom(), BG_BOTTOM);
                mesh.colored_vertex(full_rect.left_bottom(), Color32::from_rgb(10, 17, 24));
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().add(egui::Shape::mesh(mesh));

                self.render_header(ui, ctx);
                ui.add_space(10.0);
                self.render_tabs(ui);
                ui.add_space(10.0);

                match self.tab {
                    Tab::Live => self.render_live_tab(ui, ctx),
                    Tab::Profiles => self.render_profiles_tab(ui, ctx),
                    Tab::VoiceFilters => self.render_voice_filters_tab(ui),
                    Tab::Hotkeys => self.render_hotkeys_tab(ui),
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let dot_col = if self.watcher.is_running() {
                        EMERALD
                    } else {
                        CYAN
                    };
                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dr.center(), 3.5, dot_col);
                    ui.label(RichText::new(&self.status_msg).size(11.5).color(TEXT_MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {}",
                                self.config.hotkey_toggle,
                                self.config.hotkey_stop,
                                self.config.hotkey_calibrate
                            ))
                            .size(11.0)
                            .color(TEXT_MUTED),
                        );
                    });
                });
            });
    }
}

fn action_button(
    ui: &mut egui::Ui,
    size: Vec2,
    icon: IconKind,
    label: &str,
    fill: Color32,
    border: Color32,
    text_color: Color32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(
            fill.r().saturating_add(16),
            fill.g().saturating_add(16),
            fill.b().saturating_add(16),
        )
    } else {
        fill
    };
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.2, border),
        egui::StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.min.x + 24.0, rect.center().y),
        Vec2::splat(15.0),
    );
    paint_icon(ui.painter(), icon_rect, icon, text_color);
    ui.painter().text(
        Pos2::new(rect.min.x + 38.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text_color,
    );
    resp.clicked()
}

fn mini_icon_btn(ui: &mut egui::Ui, icon: IconKind, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), BTN_HOVER);
    }
    paint_icon(
        ui.painter(),
        rect.shrink(4.0),
        icon,
        if resp.hovered() { CYAN } else { TEXT_MUTED },
    );
    resp.on_hover_text(tooltip).clicked()
}

fn stat_chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.45)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).strong().color(color));
        });
}

fn lang_label(code: &str) -> &str {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| *n)
        .unwrap_or(code)
}

fn parse_hotkey(spec: &str) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    let mut code = None;
    for part in spec.split('+').map(|s| s.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "super" | "win" => mods |= Modifiers::SUPER,
            other => code = str_to_code(other),
        }
    }
    code.map(|c| HotKey::new(if mods.is_empty() { None } else { Some(mods) }, c))
}

fn str_to_code(s: &str) -> Option<Code> {
    Some(match s {
        "a" => Code::KeyA,
        "b" => Code::KeyB,
        "c" => Code::KeyC,
        "d" => Code::KeyD,
        "e" => Code::KeyE,
        "f" => Code::KeyF,
        "g" => Code::KeyG,
        "h" => Code::KeyH,
        "i" => Code::KeyI,
        "j" => Code::KeyJ,
        "k" => Code::KeyK,
        "l" => Code::KeyL,
        "m" => Code::KeyM,
        "n" => Code::KeyN,
        "o" => Code::KeyO,
        "p" => Code::KeyP,
        "q" => Code::KeyQ,
        "r" => Code::KeyR,
        "s" => Code::KeyS,
        "t" => Code::KeyT,
        "u" => Code::KeyU,
        "v" => Code::KeyV,
        "w" => Code::KeyW,
        "x" => Code::KeyX,
        "y" => Code::KeyY,
        "z" => Code::KeyZ,
        "f1" => Code::F1,
        "f2" => Code::F2,
        "f3" => Code::F3,
        "f4" => Code::F4,
        "f5" => Code::F5,
        "f6" => Code::F6,
        "f7" => Code::F7,
        "f8" => Code::F8,
        "f9" => Code::F9,
        "f10" => Code::F10,
        "f11" => Code::F11,
        "f12" => Code::F12,
        _ => return None,
    })
}

fn key_to_str(k: Key) -> Option<&'static str> {
    Some(match k {
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        _ => return None,
    })
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert(
            "segoe".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
    }
    ctx.set_fonts(fonts);
}

fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG_TOP;
    style.visuals.extreme_bg_color = Color32::from_rgb(9, 26, 38);
    style.visuals.widgets.noninteractive.bg_fill = CARD_BG;
    style.visuals.widgets.noninteractive.weak_bg_fill = CARD_BG;
    style.visuals.widgets.inactive.bg_fill = BTN_BG;
    style.visuals.widgets.inactive.weak_bg_fill = BTN_BG;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BTN_BORDER);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    style.visuals.widgets.hovered.bg_fill = BTN_HOVER;
    style.visuals.widgets.hovered.weak_bg_fill = BTN_HOVER;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, CYAN.linear_multiply(0.8));
    style.visuals.widgets.active.bg_fill = EMERALD_DARK;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, EMERALD);
    style.visuals.selection.bg_fill = Color32::from_rgb(14, 96, 114);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, CYAN);
    ctx.set_style(style);
}

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("logo", color_image, egui::TextureOptions::LINEAR))
}

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    })
}

fn load_tray_icon() -> Option<Icon> {
    let img = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn main() -> eframe::Result<()> {
    if !win_native::ensure_single_instance() {
        return Ok(());
    }

    let cfg = AppConfig::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([670.0, 710.0])
        .with_min_inner_size([600.0, 560.0]);
    if cfg.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "RocaDub",
        options,
        Box::new(|cc| Ok(Box::new(RocaDubApp::new(cc)))),
    )
}
