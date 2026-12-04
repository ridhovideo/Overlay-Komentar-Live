//! Antarmuka overlay (egui). Hanya menggambar; semua kerja berat ada di thread runtime.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand,
};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::{parse_codes, FilterAction, Settings, Shared, TtsEngine};
use crate::events::*;
use crate::fonts::FontManager;
use crate::runtime;
use crate::shape;
use crate::tts::filter::{self, Verdict};
use crate::tts::lang::{self, LANGS};

/// Tulisan pribadi di kanan bawah overlay.
const WATERMARK: &str = "ridho_video";

static HOTKEY_CLICK_THROUGH: AtomicBool = AtomicBool::new(false);
static HOTKEY_BRING_FRONT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Feed,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Display,
    Voice,
    Filter,
    Network,
}

struct SourceState {
    info: SourceInfo,
    viewers: Option<u64>,
    likes: Option<u64>,
    top: Vec<User>,
}

enum EntryKind {
    Chat(ChatMsg),
    Activity(Activity),
}

struct Entry {
    kind: EntryKind,
}

// ------------------------------------------------------------------ gambar

struct TexEntry {
    tex: egui::TextureHandle,
    used: u64,
}

struct Images {
    textures: HashMap<String, TexEntry>,
    requested: HashSet<String>,
    failed: HashSet<String>,
    tick: u64,
    cmd: UnboundedSender<Cmd>,
}

impl Images {
    fn get(&mut self, url: &str) -> Option<egui::TextureHandle> {
        if let Some(e) = self.textures.get_mut(url) {
            e.used = self.tick;
            return Some(e.tex.clone());
        }
        if !self.requested.contains(url) && !self.failed.contains(url) {
            self.requested.insert(url.to_string());
            let _ = self.cmd.send(Cmd::LoadImage(url.to_string()));
        }
        None
    }

    fn insert(&mut self, ctx: &egui::Context, img: DecodedImage) {
        let color = egui::ColorImage::from_rgba_unmultiplied(img.size, &img.rgba);
        let tex = ctx.load_texture(&img.url, color, egui::TextureOptions::LINEAR);
        self.textures.insert(
            img.url,
            TexEntry {
                tex,
                used: self.tick,
            },
        );
    }

    fn fail(&mut self, url: String) {
        self.requested.remove(&url);
        self.failed.insert(url);
    }

    /// Batasi jumlah tekstur di memori (buang yang paling lama tidak terlihat).
    fn evict(&mut self) {
        if self.textures.len() <= 240 {
            return;
        }
        let mut order: Vec<(u64, String)> = self
            .textures
            .iter()
            .map(|(k, v)| (v.used, k.clone()))
            .collect();
        order.sort();
        for (_, url) in order.into_iter().take(60) {
            self.textures.remove(&url);
            self.requested.remove(&url);
        }
    }
}

// ------------------------------------------------------------------ hotkey

struct HotKeys {
    _manager: Option<GlobalHotKeyManager>,
}

impl HotKeys {
    fn register(ctx: &egui::Context) -> Self {
        let manager = GlobalHotKeyManager::new().ok();
        if let Some(m) = &manager {
            let toggle = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyX);
            let front = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyO);
            let (toggle_id, front_id) = (toggle.id(), front.id());
            let _ = m.register(toggle);
            let _ = m.register(front);
            let ctx = ctx.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
                if ev.state == HotKeyState::Pressed {
                    if ev.id == toggle_id {
                        HOTKEY_CLICK_THROUGH.store(true, Ordering::Relaxed);
                    } else if ev.id == front_id {
                        HOTKEY_BRING_FRONT.store(true, Ordering::Relaxed);
                    }
                    ctx.request_repaint();
                }
            }));
        }
        Self { _manager: manager }
    }
}

// --------------------------------------------------------------------- app

pub struct App {
    settings: Settings,
    shared: Shared,
    cmd: UnboundedSender<Cmd>,
    rx: Receiver<AppEvent>,
    fonts: FontManager,
    images: Images,
    _hotkeys: HotKeys,

    sources: Vec<SourceState>,
    platform: Platform,
    input: String,
    connecting: bool,
    error: Option<String>,
    setup_open: bool,

    feed: VecDeque<Entry>,
    comment_count: u64,
    join: Option<(User, Instant)>,
    notice: Option<(String, Instant)>,
    live_since: Option<Instant>,

    view: View,
    tab: Tab,
    click_through: bool,
    tts_status: String,
    test_text: String,
    filter_test: String,

    placed: bool,
    frames: u32,
    save_pending: bool,
    /// Ukuran jendela terakhir yang terlihat + kapan berubah (untuk disimpan setelah tenang).
    win_size: Vec2,
    win_pos: Vec2,
    win_changed: Option<Instant>,
    /// Perbaikan bingkai Windows (lihat `winfix`).
    frameless: crate::winfix::Frameless,
}

fn apply_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = Color32::from_rgb(20, 22, 30);
    v.extreme_bg_color = Color32::from_rgb(30, 33, 44);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(20));
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.interaction.selectable_labels = false;
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Settings, demo: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        apply_style(&ctx);
        let shared: Shared = Arc::new(RwLock::new(settings.clone()));
        let (ui_tx, rx) = sync_channel::<AppEvent>(4096);
        let cmd = runtime::start(ctx.clone(), shared.clone(), ui_tx, demo);
        Self {
            settings,
            shared,
            cmd: cmd.clone(),
            rx,
            fonts: FontManager::new(),
            images: Images {
                textures: HashMap::new(),
                requested: HashSet::new(),
                failed: HashSet::new(),
                tick: 0,
                cmd,
            },
            _hotkeys: HotKeys::register(&ctx),
            sources: Vec::new(),
            platform: Platform::TikTok,
            input: String::new(),
            connecting: false,
            error: None,
            setup_open: true,
            feed: VecDeque::new(),
            comment_count: 0,
            join: None,
            notice: None,
            live_since: None,
            view: View::Feed,
            tab: Tab::Display,
            click_through: false,
            tts_status: String::new(),
            test_text: "Halo semuanya, selamat datang di live ini".into(),
            filter_test: String::new(),
            placed: false,
            frames: 0,
            save_pending: false,
            win_size: Vec2::ZERO,
            win_pos: Vec2::ZERO,
            win_changed: None,
            frameless: crate::winfix::Frameless::new(cc),
        }
    }

    // ------------------------------------------------------------ logika

    fn commit(&mut self) {
        if let Ok(mut s) = self.shared.write() {
            *s = self.settings.clone();
        }
        self.save_pending = true;
    }

    fn connect(&mut self) {
        self.connecting = true;
        self.error = None;
        let _ = self.cmd.send(Cmd::Connect {
            platform: self.platform,
            target: self.input.clone(),
        });
    }

    fn set_click_through(&mut self, ctx: &egui::Context, on: bool) {
        self.click_through = on;
        ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(on));
        if on {
            self.view = View::Feed;
        }
    }

    fn set_notice(&mut self, text: String) {
        self.notice = Some((text, Instant::now()));
    }

    fn push_entry(&mut self, ctx: &egui::Context, text: &str, kind: EntryKind) {
        self.fonts.ensure(ctx, text);
        self.feed.push_back(Entry { kind });
        while self.feed.len() > self.settings.max_entries {
            self.feed.pop_front();
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        let mut more = false;
        for i in 0..300 {
            let Ok(ev) = self.rx.try_recv() else { break };
            if i == 299 {
                more = true;
            }
            match ev {
                AppEvent::Connected(Ok(info)) => {
                    self.connecting = false;
                    self.error = None;
                    self.input.clear();
                    self.setup_open = false;
                    self.live_since.get_or_insert_with(Instant::now);
                    self.set_notice(format!(
                        "Terhubung: {} {}",
                        info.platform.name(),
                        info.label
                    ));
                    self.sources.push(SourceState {
                        info,
                        viewers: None,
                        likes: None,
                        top: Vec::new(),
                    });
                }
                AppEvent::Connected(Err(e)) => {
                    self.connecting = false;
                    self.error = Some(e);
                    self.setup_open = true;
                }
                AppEvent::SourceEnded { id, reason } => {
                    self.sources.retain(|s| s.info.id != id);
                    if self.sources.is_empty() {
                        self.live_since = None;
                        self.setup_open = true;
                    }
                    self.set_notice(reason);
                }
                AppEvent::Chat(mut msg) => {
                    self.comment_count += 1;
                    shape::apply(&mut msg.user.nickname);
                    for p in &mut msg.parts {
                        if let Part::Text(t) = p {
                            shape::apply(t);
                        }
                    }
                    let mut text = msg.user.nickname.clone();
                    for p in &msg.parts {
                        if let Part::Text(t) = p {
                            text.push_str(t);
                        }
                    }
                    self.push_entry(ctx, &text, EntryKind::Chat(msg));
                }
                AppEvent::Activity(mut a) => {
                    shape::apply(&mut a.user.nickname);
                    for p in &mut a.parts {
                        if let Part::Text(t) = p {
                            shape::apply(t);
                        }
                    }
                    let text = a.sentence();
                    self.push_entry(ctx, &text, EntryKind::Activity(a));
                }
                AppEvent::Member { mut user } => {
                    shape::apply(&mut user.nickname);
                    self.fonts.ensure(ctx, &user.nickname);
                    self.join = Some((user, Instant::now()));
                }
                AppEvent::Stats { id, patch } => {
                    if let Some(s) = self.sources.iter_mut().find(|s| s.info.id == id) {
                        if patch.viewers.is_some() {
                            s.viewers = patch.viewers;
                        }
                        if patch.likes.is_some() {
                            s.likes = patch.likes;
                        }
                        if let Some(mut top) = patch.top {
                            for u in &mut top {
                                shape::apply(&mut u.nickname);
                                self.fonts.ensure(ctx, &u.nickname);
                            }
                            s.top = top;
                        }
                    }
                }
                AppEvent::Notice(t) => self.set_notice(t),
                AppEvent::TtsStatus(t) => self.tts_status = t,
                AppEvent::Image(img) => self.images.insert(ctx, img),
                AppEvent::ImageFailed(url) => self.images.fail(url),
            }
        }
        if more {
            ctx.request_repaint();
        }
    }

    fn first_frame(&mut self, ctx: &egui::Context) {
        if self.placed || self.frames > 8 {
            return;
        }
        // Posisi tersimpan sudah dipakai saat jendela dibuat (lihat main.rs).
        if self.settings.window_pos.is_some() {
            self.placed = true;
            return;
        }
        self.frames += 1;
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        if let Some(m) = monitor {
            let size = ctx.screen_rect().size();
            let w = size.x;
            // Layar kecil (mis. 1366×768): jangan biarkan jendela lebih tinggi dari layar.
            let max_h = (m.y - 36.0 - 48.0).max(crate::config::MIN_WINDOW.1);
            if size.y > max_h {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w, max_h)));
            }
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                (m.x - w - 24.0).max(0.0),
                36.0,
            )));
            self.placed = true;
        } else {
            ctx.request_repaint();
        }
    }

    /// Ubah ukuran jendela dari semua tepi dan sudut (jendela tanpa bingkai
    /// tidak punya pegangan bawaan dari Windows, jadi dibuat manual di sini).
    fn resize_edges(&self, ctx: &egui::Context) {
        use egui::{CursorIcon, ResizeDirection as Dir};
        const EDGE: f32 = 6.0; // lebar zona tepi
        const CORNER: f32 = 18.0; // zona sudut lebih lega agar mudah dikenai

        if self.click_through {
            return;
        }
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let r = ctx.screen_rect();
        let (dl, dr, dt, db) = (p.x - r.left(), r.right() - p.x, p.y - r.top(), r.bottom() - p.y);
        if dl < 0.0 || dr < 0.0 || dt < 0.0 || db < 0.0 {
            return;
        }
        let mut x = if dl < EDGE {
            -1
        } else if dr < EDGE {
            1
        } else {
            0
        };
        let mut y = if dt < EDGE {
            -1
        } else if db < EDGE {
            1
        } else {
            0
        };
        // Di dekat sudut, tepi diperlebar menjadi sudut.
        if x == 0 && y != 0 {
            if dl < CORNER {
                x = -1;
            } else if dr < CORNER {
                x = 1;
            }
        } else if y == 0 && x != 0 {
            if dt < CORNER {
                y = -1;
            } else if db < CORNER {
                y = 1;
            }
        }
        let (dir, icon) = match (x, y) {
            (-1, -1) => (Dir::NorthWest, CursorIcon::ResizeNwSe),
            (1, 1) => (Dir::SouthEast, CursorIcon::ResizeNwSe),
            (1, -1) => (Dir::NorthEast, CursorIcon::ResizeNeSw),
            (-1, 1) => (Dir::SouthWest, CursorIcon::ResizeNeSw),
            (-1, 0) => (Dir::West, CursorIcon::ResizeHorizontal),
            (1, 0) => (Dir::East, CursorIcon::ResizeHorizontal),
            (0, -1) => (Dir::North, CursorIcon::ResizeVertical),
            (0, 1) => (Dir::South, CursorIcon::ResizeVertical),
            _ => return,
        };
        ctx.set_cursor_icon(icon);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }

    /// Ingat ukuran & posisi jendela: disimpan setelah pengguna selesai menggeser/menariknya.
    fn track_window_size(&mut self, ctx: &egui::Context) {
        let size = ctx.screen_rect().size();
        // Saat di-minimize Windows melaporkan ukuran/posisi palsu: jangan disimpan.
        let (minimized, outer) = ctx.input(|i| {
            let v = i.viewport();
            (v.minimized == Some(true), v.outer_rect)
        });
        if minimized || size.x < crate::config::MIN_WINDOW.0 || size.y < crate::config::MIN_WINDOW.1
        {
            return;
        }
        let pos = outer.map(|r| r.min.to_vec2()).unwrap_or(Vec2::ZERO);
        if self.win_size == Vec2::ZERO {
            self.win_size = size;
            self.win_pos = pos;
            return;
        }
        if (size - self.win_size).abs().max_elem() > 0.5 || (pos - self.win_pos).abs().max_elem() > 0.5
        {
            self.win_size = size;
            self.win_pos = pos;
            self.win_changed = Some(Instant::now());
        }
        if let Some(t) = self.win_changed {
            let settle = Duration::from_millis(600);
            if t.elapsed() >= settle && !ctx.input(|i| i.pointer.any_down()) {
                self.win_changed = None;
                self.save_window(size, outer.is_some().then_some(pos));
            } else {
                ctx.request_repaint_after(settle);
            }
        }
    }

    fn save_window(&mut self, size: Vec2, pos: Option<Vec2>) {
        self.settings.window_size = [size.x, size.y];
        if let Some(p) = pos {
            self.settings.window_pos = Some([p.x, p.y]);
        }
        self.settings.save();
    }

    fn handle_hotkeys(&mut self, ctx: &egui::Context) {
        if HOTKEY_CLICK_THROUGH.swap(false, Ordering::Relaxed) {
            let on = !self.click_through;
            self.set_click_through(ctx, on);
        }
        if HOTKEY_BRING_FRONT.swap(false, Ordering::Relaxed) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    fn housekeeping(&mut self, ctx: &egui::Context) {
        self.images.tick += 1;
        self.images.evict();

        if self.live_since.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if let Some((_, t)) = &self.join {
            let left = Duration::from_secs(5).saturating_sub(t.elapsed());
            if left.is_zero() {
                self.join = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if let Some((_, t)) = &self.notice {
            let left = Duration::from_secs(7).saturating_sub(t.elapsed());
            if left.is_zero() {
                self.notice = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }
        // Simpan config setelah pengguna selesai menggeser slider.
        if self.save_pending && !ctx.input(|i| i.pointer.any_down()) {
            self.settings.save();
            self.save_pending = false;
        }
    }

    // --------------------------------------------------------------- gambar UI

    /// Seluruh area `ui` bisa dipakai menyeret jendela. Didaftarkan lebih dulu,
    /// jadi tombol/kolom isian yang digambar sesudahnya tetap menang saat diklik.
    fn drag_background(&self, ui: &mut Ui, ctx: &egui::Context, name: &str) {
        let resp = ui.interact(ui.max_rect(), ui.id().with(name), Sense::drag());
        if resp.drag_started() && !self.click_through {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }

    fn header_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.drag_background(ui, ctx, "header_drag");
        let mut changed = false;
        // Panel sempit: label dipersingkat supaya tombol tidak menimpa judul.
        let narrow = ui.available_width() < 330.0;
        ui.horizontal(|ui| {
            let live = self.live_since.is_some();
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            let dot = if live {
                Color32::from_rgb(255, 59, 92)
            } else {
                Color32::from_gray(110)
            };
            ui.painter().circle_filled(rect.center(), 4.5, dot);
            let text = match (self.live_since, narrow) {
                (Some(t), false) => format!("LIVE  {}", fmt_duration(t.elapsed())),
                (Some(_), true) => "LIVE".to_string(),
                (None, false) => "Belum LIVE".to_string(),
                (None, true) => String::new(),
            };
            if !text.is_empty() {
                ui.label(RichText::new(text).strong().size(13.0));
            }

            if self.click_through {
                ui.label(
                    RichText::new("Klik-tembus aktif · Ctrl+Shift+X untuk keluar")
                        .size(11.0)
                        .color(Color32::from_white_alpha(110)),
                );
                return;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if header_button(ui, "×", Color32::from_rgb(120, 40, 50)).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if header_button(ui, "–", Color32::from_white_alpha(18)).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                let set_label = match (self.view == View::Settings, narrow) {
                    (true, _) => "Tutup",
                    (false, true) => "⚙",
                    (false, false) => "Atur",
                };
                if header_button(ui, set_label, Color32::from_white_alpha(18)).clicked() {
                    self.view = if self.view == View::Settings {
                        View::Feed
                    } else {
                        View::Settings
                    };
                }
                let (tts_label, tts_fill) = match (self.settings.tts.enabled, narrow) {
                    (true, false) => ("TTS aktif", Color32::from_rgb(30, 110, 70)),
                    (true, true) => ("TTS", Color32::from_rgb(30, 110, 70)),
                    (false, false) => ("TTS mati", Color32::from_white_alpha(18)),
                    (false, true) => ("TTS ✕", Color32::from_white_alpha(18)),
                };
                if header_button(ui, tts_label, tts_fill).clicked() {
                    self.settings.tts.enabled = !self.settings.tts.enabled;
                    changed = true;
                }
                // Ganti bahasa suara dengan satu klik: Otomatis -> ID -> EN -> MS -> Otomatis.
                let (lang_label, lang_tip) = if self.settings.tts.auto_detect {
                    ("Auto".to_string(), "Bahasa suara: otomatis (klik untuk ganti)".to_string())
                } else {
                    let code = self.settings.tts.default_lang.to_uppercase();
                    let tip = format!("Bahasa suara: {} (klik untuk ganti)", lang::lang_name(&self.settings.tts.default_lang));
                    (code, tip)
                };
                if header_button(ui, &lang_label, Color32::from_white_alpha(18))
                    .on_hover_text(lang_tip)
                    .clicked()
                {
                    let t = &mut self.settings.tts;
                    match (t.auto_detect, t.default_lang.as_str()) {
                        (true, _) => {
                            t.auto_detect = false;
                            t.default_lang = "id".into();
                        }
                        (false, "id") => t.default_lang = "en".into(),
                        (false, "en") => t.default_lang = "ms".into(),
                        _ => t.auto_detect = true,
                    }
                    changed = true;
                }
                // Sisa ruang = area seret jendela.
                let rest = ui.available_width().max(8.0);
                let (_, resp) = ui.allocate_exact_size(vec2(rest, 22.0), Sense::click_and_drag());
                if resp.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
            });
        });
        if changed {
            self.commit();
        }
        if self.click_through || self.view == View::Settings {
            return;
        }

        // Sumber LIVE
        let mut disconnect: Option<String> = None;
        let open = self.setup_open;
        let resp = egui::CollapsingHeader::new(RichText::new("Sumber LIVE").size(13.0).strong())
            .open(Some(open))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("platform")
                        .selected_text(self.platform.name())
                        .width(88.0)
                        .show_ui(ui, |ui| {
                            for p in Platform::ALL {
                                ui.selectable_value(&mut self.platform, p, p.name());
                            }
                        });
                    let width = (ui.available_width() - 92.0).max(60.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.input)
                            .hint_text(self.platform.hint())
                            .desired_width(width),
                    );
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let label = if self.connecting {
                        "Menyambung…"
                    } else {
                        "Tambah"
                    };
                    let clicked = ui
                        .add_enabled(!self.connecting, egui::Button::new(label))
                        .clicked();
                    if (clicked || enter) && !self.connecting {
                        self.connect();
                    }
                });
                if let Some(e) = &self.error {
                    ui.label(
                        RichText::new(e)
                            .size(12.0)
                            .color(Color32::from_rgb(255, 130, 130)),
                    );
                }
            });
        if resp.header_response.clicked() {
            self.setup_open = !self.setup_open;
        }

        // Sumber yang terhubung + statistik. Dibungkus (wrapped) agar saat panel dikecilkan,
        // penonton/like turun ke baris berikutnya dan tidak menabrak elemen lain.
        for s in &self.sources {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("×").on_hover_text("Putuskan").clicked() {
                    disconnect = Some(s.info.id.clone());
                }
                let [r, g, b] = s.info.platform.color();
                let color = Color32::from_rgb(r, g, b);
                ui.label(
                    RichText::new(s.info.platform.name())
                        .strong()
                        .size(12.0)
                        .color(color),
                );
                ui.label(RichText::new(&s.info.label).size(12.0));
                let mut stats = Vec::new();
                if let Some(v) = s.viewers {
                    stats.push(format!("Penonton {}", fmt_num(v)));
                }
                if let Some(l) = s.likes {
                    stats.push(format!("Like {}", fmt_num(l)));
                }
                if !stats.is_empty() {
                    ui.label(
                        RichText::new(stats.join(" · "))
                            .size(11.5)
                            .color(Color32::from_white_alpha(140)),
                    );
                }
            });
        }
        if let Some(id) = disconnect {
            let _ = self.cmd.send(Cmd::Disconnect(id));
        }

        // Top penonton & penonton baru
        let top: Vec<&str> = self
            .sources
            .iter()
            .flat_map(|s| s.top.iter())
            .map(|u| u.display_name())
            .take(3)
            .collect();
        if !top.is_empty() {
            ui.label(
                RichText::new(format!("Top: {}", top.join(" · ")))
                    .size(11.5)
                    .color(Color32::from_rgb(255, 214, 102)),
            );
        }
        if let Some((u, _)) = &self.join {
            ui.label(
                RichText::new(format!("+ {} bergabung", u.display_name()))
                    .size(11.5)
                    .color(Color32::from_rgb(120, 220, 160)),
            );
        }
    }

    fn footer_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.drag_background(ui, ctx, "footer_drag");
        let left = match &self.notice {
            Some((t, _)) => t.clone(),
            None => format!("{} komentar", fmt_num(self.comment_count)),
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Kanan bawah: tulisan pribadi.
            ui.label(
                RichText::new(WATERMARK)
                    .size(11.0)
                    .color(Color32::from_white_alpha(150)),
            );

            // Pegangan ubah ukuran.
            let (rect, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::drag());
            let c = Color32::from_white_alpha(if resp.hovered() { 150 } else { 70 });
            for i in 0..3 {
                let d = 4.0 * (i as f32 + 1.0);
                ui.painter().line_segment(
                    [
                        pos2(rect.right() - d, rect.bottom() - 2.0),
                        pos2(rect.right() - 2.0, rect.bottom() - d),
                    ],
                    Stroke::new(1.2, c),
                );
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }
            if resp.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(
                    egui::ResizeDirection::SouthEast,
                ));
            }

            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(left)
                            .size(11.0)
                            .color(Color32::from_white_alpha(120)),
                    )
                    .truncate(),
                );
            });
        });
    }

    fn feed_view(&mut self, ui: &mut Ui) {
        let App {
            feed,
            images,
            settings,
            ..
        } = self;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            // Seret mouse = blok teks (bukan menggulung); roda mouse tetap menggulung.
            .drag_to_scroll(false)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if feed.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Belum ada komentar.\nTambahkan sumber LIVE di atas.")
                                .size(13.0)
                                .color(Color32::from_white_alpha(110)),
                        );
                    });
                }
                for entry in feed.iter() {
                    match &entry.kind {
                        EntryKind::Chat(m) => chat_ui(ui, m, images, settings),
                        EntryKind::Activity(a) => activity_ui(ui, a, images, settings),
                    }
                }
                ui.add_space(4.0);
            });
    }

    // ------------------------------------------------------------ pengaturan

    fn settings_view(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if ui.button("Kembali").clicked() {
                self.view = View::Feed;
            }
            for (tab, name) in [
                (Tab::Display, "Tampilan"),
                (Tab::Voice, "Suara"),
                (Tab::Filter, "Filter"),
                (Tab::Network, "Jaringan"),
            ] {
                ui.selectable_value(&mut self.tab, tab, name);
            }
        });
        ui.separator();
        let mut changed = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                match self.tab {
                    Tab::Display => changed |= self.tab_display(ui, ctx),
                    Tab::Voice => changed |= self.tab_voice(ui),
                    Tab::Filter => changed |= self.tab_filter(ui),
                    Tab::Network => changed |= self.tab_network(ui),
                }
                ui.add_space(8.0);
            });
        if changed {
            self.commit();
        }
    }

    fn tab_display(&mut self, ui: &mut Ui, ctx: &egui::Context) -> bool {
        let mut changed = false;
        let s = &mut self.settings;
        changed |= ui
            .add(egui::Slider::new(&mut s.font_size, 10.0..=40.0).text("Ukuran huruf"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut s.opacity, 0.2..=1.0).text("Opasitas latar"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut s.max_entries, 10..=300).text("Maks. komentar tampil"))
            .changed();
        changed |= ui
            .checkbox(&mut s.show_avatars, "Tampilkan foto profil & emote")
            .changed();
        if ui
            .checkbox(&mut s.always_on_top, "Selalu di atas")
            .changed()
        {
            changed = true;
            let level = if s.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        }
        ui.horizontal(|ui| {
            ui.label("Ukuran jendela:");
            for (name, size) in [
                ("Kecil", vec2(380.0, 560.0)),
                ("Sedang", vec2(460.0, 780.0)),
                ("Besar", vec2(560.0, 900.0)),
            ] {
                if ui.button(name).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                }
            }
        });
        ui.separator();
        if ui.button("Aktifkan klik-tembus").clicked() {
            self.set_click_through(ctx, true);
        }
        ui.label(
            RichText::new("Klik-tembus: mouse menembus overlay ke game/aplikasi di bawahnya.\nCtrl+Shift+X = hidup/mati klik-tembus\nCtrl+Shift+O = munculkan overlay ke depan")
                .size(11.5)
                .color(Color32::from_white_alpha(130)),
        );
        ui.separator();
        if ui.button("Putuskan semua sumber").clicked() {
            let _ = self.cmd.send(Cmd::DisconnectAll);
        }
        changed
    }

    fn tab_voice(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let s = &mut self.settings.tts;
        changed |= ui
            .checkbox(
                &mut s.enabled,
                "Aktifkan TTS (komentar masuk dibacakan otomatis)",
            )
            .changed();
        ui.label(
            RichText::new("Pilih mesin suara dan bahasa yang dibacakan. Komentar tetap tampil apa adanya.")
                .size(11.5)
                .color(Color32::from_white_alpha(130)),
        );

        // --- Mesin suara
        ui.horizontal(|ui| {
            ui.label("Mesin suara:");
            egui::ComboBox::from_id_salt("tts_engine")
                .selected_text(match s.engine {
                    TtsEngine::Google => "Google (semua bahasa)",
                    TtsEngine::TtsFree => "Google Standard (id / ms / en)",
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(&mut s.engine, TtsEngine::Google, "Google (semua bahasa)")
                        .changed();
                    changed |= ui
                        .selectable_value(
                            &mut s.engine,
                            TtsEngine::TtsFree,
                            "Google Standard (id / ms / en)",
                        )
                        .changed();
                });
        });
        if s.engine == TtsEngine::TtsFree {
            ui.horizontal(|ui| {
                ui.label("Varian suara:");
                for v in ["A", "B", "C", "D"] {
                    if ui
                        .selectable_label(s.voice_variant == v, format!("Standard-{v}"))
                        .clicked()
                    {
                        s.voice_variant = v.to_string();
                        changed = true;
                    }
                }
            });
            ui.label(
                RichText::new("Memakai layanan ttsfree.com (tanpa akun, tidak resmi). Hanya untuk Indonesia, Melayu, dan Inggris — bahasa lain & saat gagal otomatis memakai Google. Untuk pemakaian berat, Google lebih stabil.")
                    .size(11.5)
                    .color(Color32::from_white_alpha(130)),
            );
        }

        // --- Bahasa: pilih cepat
        ui.horizontal_wrapped(|ui| {
            ui.label("Bahasa suara:");
            let auto = s.auto_detect;
            if ui.selectable_label(auto, "Otomatis").clicked() {
                s.auto_detect = true;
                changed = true;
            }
            for (code, name) in [("id", "Indonesia"), ("en", "Inggris"), ("ms", "Melayu")] {
                let on = !auto && s.default_lang == code;
                if ui.selectable_label(on, name).clicked() {
                    s.auto_detect = false;
                    s.default_lang = code.to_string();
                    changed = true;
                }
            }
        });
        ui.label(
            RichText::new("Otomatis = bahasa tiap komentar dikenali sendiri. Pilih satu bahasa = semua komentar dibacakan dengan suara itu.")
                .size(11.5)
                .color(Color32::from_white_alpha(130)),
        );

        let mut vol = (s.volume * 100.0).round();
        if ui
            .add(
                egui::Slider::new(&mut vol, 0.0..=100.0)
                    .suffix("%")
                    .text("Volume"),
            )
            .changed()
        {
            s.volume = vol / 100.0;
            changed = true;
        }

        ui.separator();
        changed |= ui
            .checkbox(&mut s.auto_detect, "Deteksi bahasa otomatis (semua bahasa)")
            .changed();
        ui.horizontal(|ui| {
            ui.label("Bahasa utama / cadangan:");
            egui::ComboBox::from_id_salt("deflang")
                .selected_text(lang::lang_name(&s.default_lang))
                .width(170.0)
                .show_ui(ui, |ui| {
                    for l in LANGS {
                        let on = s.default_lang == l.code;
                        if ui
                            .selectable_label(on, format!("{} ({})", l.name, l.code))
                            .clicked()
                        {
                            s.default_lang = l.code.to_string();
                            changed = true;
                        }
                    }
                });
        });
        ui.label(
            RichText::new("Bahasa utama dipakai untuk komentar pendek/ambigu (mis. \"wkwk\"), atau untuk semua komentar bila deteksi dimatikan.")
                .size(11.5)
                .color(Color32::from_white_alpha(130)),
        );
        ui.horizontal(|ui| {
            ui.label("Batasi deteksi ke:");
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut s.detect_langs)
                        .hint_text("kode bahasa, mis. id, en, ms (kosong = semua)")
                        .desired_width(f32::INFINITY),
                )
                .changed();
        });

        ui.separator();
        ui.label(RichText::new("Sumber yang dibaca").strong());
        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut s.sources.tiktok, "TikTok").changed();
            changed |= ui.checkbox(&mut s.sources.youtube, "YouTube").changed();
            changed |= ui.checkbox(&mut s.sources.twitch, "Twitch").changed();
        });
        changed |= ui
            .checkbox(&mut s.speak_name, "Sebutkan nama pengirim")
            .changed();
        changed |= ui
            .checkbox(
                &mut s.read_notifications,
                "Bacakan notifikasi (gift, follow, share, sub)",
            )
            .changed();

        ui.separator();
        ui.label(RichText::new("Pembersih & anti-spam").strong());
        changed |= ui.checkbox(&mut s.strip_emoji, "Buang emoji").changed();
        changed |= ui
            .checkbox(&mut s.strip_urls, "Buang tautan (http, www)")
            .changed();
        changed |= ui
            .checkbox(
                &mut s.skip_commands,
                "Lewati perintah chat (diawali ! atau /)",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut s.collapse_repeats,
                "Ringkas huruf berulang (aaaaa, wkwkwkwk)",
            )
            .changed();
        ui.horizontal(|ui| {
            ui.label("Maks. karakter:");
            changed |= ui
                .add(egui::DragValue::new(&mut s.max_chars).range(20..=400))
                .changed();
            ui.label("Antrean maks.:");
            changed |= ui
                .add(egui::DragValue::new(&mut s.queue_max).range(1..=100))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Jeda per pengguna (dtk):");
            changed |= ui
                .add(egui::DragValue::new(&mut s.user_cooldown_secs).range(0..=60))
                .changed();
            ui.label("Anti-ulang (dtk):");
            changed |= ui
                .add(egui::DragValue::new(&mut s.repeat_window_secs).range(0..=300))
                .changed();
        });

        ui.separator();
        ui.label(RichText::new("Tes suara").strong());
        ui.add(egui::TextEdit::singleline(&mut self.test_text).desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            if ui.button("Bacakan").clicked() {
                let _ = self.cmd.send(Cmd::TestVoice(self.test_text.clone()));
            }
            if ui.button("Hentikan & kosongkan antrean").clicked() {
                let _ = self.cmd.send(Cmd::ClearSpeech);
            }
        });
        if !self.tts_status.is_empty() {
            let bad = self.tts_status.starts_with("Gagal") || self.tts_status.contains("tidak");
            let color = if bad {
                Color32::from_rgb(255, 150, 120)
            } else {
                Color32::from_rgb(130, 220, 160)
            };
            ui.label(RichText::new(&self.tts_status).size(11.5).color(color));
        }
        changed
    }

    fn tab_filter(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let f = &mut self.settings.filter;
        changed |= ui
            .checkbox(&mut f.enabled, "Aktifkan mode filter")
            .changed();
        ui.label(
            RichText::new("Komentar yang kena filter tidak dibacakan TTS (tetap tampil di overlay, diberi tanda \"difilter\").")
                .size(11.5)
                .color(Color32::from_white_alpha(130)),
        );
        ui.horizontal(|ui| {
            changed |= ui
                .radio_value(
                    &mut f.action,
                    FilterAction::SkipComment,
                    "Lewati seluruh komentar",
                )
                .changed();
            changed |= ui
                .radio_value(&mut f.action, FilterAction::CensorWord, "Sensor kata saja")
                .changed();
        });
        changed |= ui
            .checkbox(
                &mut f.smart,
                "Deteksi variasi (a.n.j.i.n.g, 4nj1ng, anjiiing)",
            )
            .changed();
        changed |= ui
            .checkbox(&mut f.whole_word, "Cocokkan kata utuh saja")
            .changed();
        changed |= ui
            .checkbox(
                &mut f.hide_from_overlay,
                "Sembunyikan komentar terfilter dari overlay",
            )
            .changed();

        ui.label(RichText::new("Kata / frasa terlarang (satu per baris)").strong());
        changed |= ui
            .add(
                egui::TextEdit::multiline(&mut f.words)
                    .hint_text("contoh:\nkata kasar\nlink bio\njudi")
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            )
            .changed();

        ui.separator();
        ui.label(RichText::new("Filter bahasa").strong());
        ui.horizontal(|ui| {
            ui.label("Hanya baca:");
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut f.only_langs)
                        .hint_text("mis. id, ms, en (kosong = semua)")
                        .desired_width(f32::INFINITY),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Jangan baca:");
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut f.block_langs)
                        .hint_text("mis. ru, ar")
                        .desired_width(f32::INFINITY),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Minimal huruf/angka:");
            changed |= ui
                .add(egui::DragValue::new(&mut f.min_letters).range(0..=20))
                .changed();
        });

        ui.separator();
        ui.label(RichText::new("Uji filter").strong());
        ui.add(
            egui::TextEdit::singleline(&mut self.filter_test)
                .hint_text("ketik contoh komentar…")
                .desired_width(f32::INFINITY),
        );
        if !self.filter_test.trim().is_empty() {
            let tts = &self.settings.tts;
            let fl = &self.settings.filter;
            let (text, color) = match filter::evaluate(&self.filter_test, tts, fl) {
                Verdict::Speak(t) => {
                    let default = tts.default_lang.trim().to_lowercase();
                    let code = if tts.auto_detect {
                        lang::detect(&t, &default, &parse_codes(&tts.detect_langs))
                    } else {
                        default
                    };
                    match filter::language_allowed(&code, fl) {
                        Ok(()) => (
                            format!("Akan dibaca [{}]: {t}", lang::lang_name(&code)),
                            Color32::from_rgb(130, 220, 160),
                        ),
                        Err(e) => (
                            format!("Diblokir filter: {e}"),
                            Color32::from_rgb(255, 180, 100),
                        ),
                    }
                }
                Verdict::Skipped(r) => (format!("Dilewati: {r}"), Color32::from_white_alpha(150)),
                Verdict::Filtered(r) => (
                    format!("Diblokir filter: {r}"),
                    Color32::from_rgb(255, 180, 100),
                ),
            };
            ui.label(RichText::new(text).size(12.0).color(color));
        }
        changed
    }

    fn tab_network(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let s = &mut self.settings;
        ui.label(RichText::new("TikTok").strong());
        ui.label(
            RichText::new("TikTok butuh sign server pihak ketiga (Euler Stream). Tanpa API key biasanya tetap bisa, tetapi dibatasi. Bila muncul error 401/402/403/429, buat API key di eulerstream.com lalu isi di bawah.")
                .size(11.5)
                .color(Color32::from_white_alpha(130)),
        );
        ui.horizontal(|ui| {
            ui.label("API key:");
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut s.euler_api_key)
                        .password(true)
                        .desired_width(f32::INFINITY),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Alamat sign server:");
            changed |= ui
                .add(egui::TextEdit::singleline(&mut s.sign_api_url).desired_width(f32::INFINITY))
                .changed();
        });
        changed
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frameless.ensure();
        self.first_frame(ctx);
        self.drain_events(ctx);
        self.handle_hotkeys(ctx);
        self.resize_edges(ctx);
        self.track_window_size(ctx);

        // Latar bulat semi-transparan (opasitas diatur di pengaturan).
        let screen = ctx.screen_rect();
        let alpha = (self.settings.opacity * 255.0).round() as u8;
        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(
            screen,
            CornerRadius::same(16),
            Color32::from_rgba_unmultiplied(11, 12, 17, alpha),
        );
        painter.rect_stroke(
            screen.shrink(0.5),
            CornerRadius::same(16),
            Stroke::new(1.0, Color32::from_white_alpha(28)),
            StrokeKind::Inside,
        );

        egui::TopBottomPanel::top("header")
            .frame(Frame::new().inner_margin(Margin::symmetric(12, 10)))
            .show_separator_line(false)
            .show(ctx, |ui| self.header_ui(ui, ctx));

        egui::TopBottomPanel::bottom("footer")
            .frame(Frame::new().inner_margin(Margin::symmetric(12, 6)))
            .show_separator_line(false)
            .show(ctx, |ui| self.footer_ui(ui, ctx));

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin::symmetric(12, 0)))
            .show(ctx, |ui| match self.view {
                View::Feed => self.feed_view(ui),
                View::Settings => self.settings_view(ui, ctx),
            });

        self.housekeeping(ctx);
    }
}

// ----------------------------------------------------------------- widget

fn header_button(ui: &mut Ui, text: &str, fill: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.0))
            .fill(fill)
            .corner_radius(CornerRadius::same(8)),
    )
}

fn name_color(name: &str) -> Color32 {
    let mut h: u32 = 2_166_136_261;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16_777_619);
    }
    let hue = (h % 360) as f32 / 60.0;
    let (s, v) = (0.55f32, 0.95f32);
    let c = v * s;
    let x = c * (1.0 - ((hue % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match hue as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn fmt_duration(d: Duration) -> String {
    let t = d.as_secs();
    format!("{:02}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60)
}

fn avatar(ui: &mut Ui, images: &mut Images, user: &User, show: bool, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if show && !user.avatar.is_empty() {
        if let Some(tex) = images.get(&user.avatar) {
            egui::Image::new((tex.id(), Vec2::splat(size)))
                .corner_radius(CornerRadius::same((size / 2.0) as u8))
                .paint_at(ui, rect);
            return;
        }
    }
    let name = user.display_name();
    let letter = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    ui.painter().circle_filled(
        rect.center(),
        size / 2.0,
        name_color(name).gamma_multiply(0.45),
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::proportional(size * 0.5),
        Color32::from_white_alpha(230),
    );
}

fn parts_ui(ui: &mut Ui, parts: &[Part], images: &mut Images, fs: f32, show_images: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for p in parts {
            match p {
                Part::Text(t) => {
                    // Bisa diblok dengan mouse lalu Ctrl+C untuk menyalin.
                    ui.add(
                        egui::Label::new(
                            RichText::new(t).size(fs).color(Color32::from_gray(238)),
                        )
                        .selectable(true),
                    );
                }
                Part::Image { url, alt } => {
                    let tex = if show_images { images.get(url) } else { None };
                    match tex {
                        Some(tex) => {
                            let h = fs * 1.5;
                            let s = tex.size_vec2();
                            let w = h * s.x / s.y.max(1.0);
                            ui.add(egui::Image::new((tex.id(), vec2(w, h))));
                        }
                        None => {
                            ui.label(
                                RichText::new(format!("[{alt}]"))
                                    .size(fs * 0.8)
                                    .color(Color32::from_white_alpha(100)),
                            );
                        }
                    }
                }
            }
        }
    });
}

fn platform_badge(ui: &mut Ui, p: Platform) {
    let [r, g, b] = p.color();
    Frame::new()
        .fill(Color32::from_rgb(r, g, b))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(p.name())
                    .size(9.5)
                    .strong()
                    .color(Color32::WHITE),
            );
        });
}

fn chat_ui(ui: &mut Ui, m: &ChatMsg, images: &mut Images, st: &Settings) {
    Frame::new()
        .fill(Color32::from_white_alpha(14))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                avatar(ui, images, &m.user, st.show_avatars, 36.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let name = m.user.display_name();
                        ui.add(
                            egui::Label::new(
                                RichText::new(name)
                                    .strong()
                                    .size(st.font_size * 0.82)
                                    .color(name_color(name)),
                            )
                            .selectable(true),
                        );
                        if !m.user.username.is_empty() && m.user.username != m.user.nickname {
                            ui.label(
                                RichText::new(format!("@{}", m.user.username))
                                    .size(st.font_size * 0.66)
                                    .color(Color32::from_white_alpha(100)),
                            );
                        }
                        match m.speech {
                            Speech::Filtered => {
                                ui.label(
                                    RichText::new("difilter")
                                        .size(10.0)
                                        .color(Color32::from_rgb(255, 170, 90)),
                                );
                            }
                            Speech::Queued => {
                                ui.label(
                                    RichText::new("dibaca")
                                        .size(10.0)
                                        .color(Color32::from_rgb(110, 200, 150)),
                                );
                            }
                            _ => {}
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            platform_badge(ui, m.platform)
                        });
                    });
                    parts_ui(ui, &m.parts, images, st.font_size, st.show_avatars);
                });
            });
        });
}

fn activity_ui(ui: &mut Ui, a: &Activity, images: &mut Images, st: &Settings) {
    let (color, image): (Color32, Option<&str>) = match &a.kind {
        ActivityKind::Gift { image, .. } => (Color32::from_rgb(255, 196, 61), Some(image.as_str())),
        ActivityKind::Share => (Color32::from_rgb(90, 160, 255), None),
        ActivityKind::Follow => (Color32::from_rgb(90, 210, 150), None),
        ActivityKind::SuperChat { sticker, .. } => {
            (Color32::from_rgb(255, 120, 90), Some(sticker.as_str()))
        }
        ActivityKind::Membership => (Color32::from_rgb(70, 200, 120), None),
        ActivityKind::Cheer { .. } => (Color32::from_rgb(160, 110, 255), None),
        ActivityKind::Subscription => (Color32::from_rgb(160, 110, 255), None),
    };
    Frame::new()
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(url) = image.filter(|u| !u.is_empty() && st.show_avatars) {
                    if let Some(tex) = images.get(url) {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(28.0))));
                    }
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(a.sentence())
                            .size(st.font_size * 0.88)
                            .strong()
                            .color(color),
                    );
                    if !a.parts.is_empty() {
                        parts_ui(ui, &a.parts, images, st.font_size * 0.9, st.show_avatars);
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    platform_badge(ui, a.platform)
                });
            });
        });
}
