//! Native desktop front-end (egui / eframe).

pub mod blocks_ui;
pub mod editor;
pub mod gfx;
pub mod library;
pub mod lobby;
pub mod paint;
pub mod stage;

use crate::assets::MediaLibrary;
use crate::audio::AppAudio;
use crate::record::Recorder;
use crate::storage::AppStore;
use eframe::egui::{self, Color32, Key, Painter, Pos2, Rect};
use gfx::{View, VH, VW};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// egui subtracts its default `predicted_dt` (1/60 s) from every
/// `request_repaint_after` delay, while eframe starts the timer after the
/// current frame. Add it back so a requested delay is the real interval.
pub(crate) fn request_repaint_after(ctx: &egui::Context, delay: std::time::Duration) {
    let compensation = std::time::Duration::from_nanos(13_500_000);
    ctx.request_repaint_after(delay.saturating_add(compensation));
}

/// One frame of pointer/keyboard state translated into the virtual canvas.
#[derive(Clone, Debug, Default)]
pub struct FrameInput {
    pub ptr: Option<Pos2>,
    pub pressed: bool,
    pub released: bool,
    pub down: bool,
    pub secondary_clicked: bool,
    pub double_clicked: bool,
    pub scroll_y: f32,
    pub keys: Vec<Key>,
    pub text: String,
    pub modifiers: egui::Modifiers,
}

impl FrameInput {
    pub fn key_pressed(&self, key: Key) -> bool {
        self.keys.contains(&key)
    }
}

/// Services shared with the lobby and editor.  Borrowed for one frame so the
/// app keeps ownership of the store, textures, audio and recorder.
pub struct UiEnv<'a> {
    pub ctx: &'a egui::Context,
    pub tex: &'a mut gfx::Textures,
    pub audio: Rc<RefCell<AppAudio>>,
    pub recorder: &'a mut Recorder,
    pub media: &'a MediaLibrary,
    pub store: &'a AppStore,
    pub assets: &'a Path,
}

impl<'a> UiEnv<'a> {
    /// Resolve a bundled asset path and draw it, caching in `tex`.
    pub fn draw_builtin(
        &mut self,
        painter: &egui::Painter,
        view: View,
        rel: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Color32,
    ) -> bool {
        let path = self.assets.join(rel);
        let key = format!("builtin:{rel}");
        if let Some(tex) = self.tex.get_file(self.ctx, &key, &path, 2.0) {
            gfx::image_v(painter, view, tex, x, y, w, h, tint);
            true
        } else {
            false
        }
    }

    /// Draw a character/background/sound asset for the active project (project
    /// media first, then library), caching by path.
    pub fn draw_project_asset(
        &mut self,
        painter: &egui::Painter,
        view: View,
        project_id: &str,
        category: &str,
        filename: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Color32,
    ) -> bool {
        let Some(path) = self
            .store
            .resolve_asset_path(project_id, category, filename)
        else {
            return false;
        };
        let key = format!("proj:{}:{filename}", path.display());
        if let Some(tex) = self.tex.get_file(self.ctx, &key, &path, 2.0) {
            gfx::image_v(painter, view, tex, x, y, w, h, tint);
            true
        } else {
            false
        }
    }

    pub fn play_ui_sound(&mut self, filename: &str) {
        self.audio.borrow_mut().play_ui(filename);
    }
}

pub enum AppAction {
    None,
    OpenProject(String),
    OpenSample(PathBuf),
    BackToLobby,
    Error(String),
    Toast(String),
}

pub struct ScratchJrApp {
    pub store: AppStore,
    pub assets: PathBuf,
    pub media: MediaLibrary,
    pub tex: gfx::Textures,
    pub audio: Rc<RefCell<AppAudio>>,
    pub recorder: Recorder,
    pub lobby: lobby::LobbyState,
    pub editor: Option<Box<editor::EditorState>>,
    pub error: Option<String>,
    pub toast: Option<(String, f64)>,
    pub started_at: std::time::Instant,
    /// Start instant of the most recently rendered frame (used for frame pacing).
    frame_start: std::time::Instant,
    pub active_project_preview: HashMap<String, crate::model::Project>,
}

impl ScratchJrApp {
    pub fn new(cc: &eframe::CreationContext<'_>, store: AppStore, assets: PathBuf) -> Self {
        let media = MediaLibrary::load(&assets).unwrap_or_default();
        let mut app = Self {
            store,
            assets,
            media,
            tex: gfx::Textures::new(),
            audio: Rc::new(RefCell::new(AppAudio::new())),
            recorder: Recorder::new(),
            lobby: lobby::LobbyState::default(),
            editor: None,
            error: None,
            toast: None,
            started_at: std::time::Instant::now(),
            frame_start: std::time::Instant::now(),
            active_project_preview: HashMap::new(),
        };
        app.install_fonts(&cc.egui_ctx);
        app.audio
            .borrow()
            .set_project(None, Some(app.store.clone()));
        app.lobby.init(&app.store, &app.assets);
        app.lobby.refresh(&app.store);
        if let Ok(name) = std::env::var("SCRATCHJR_RUST_SAMPLE") {
            // Development helper: open a bundled sample directly.
            app.lobby.screen = lobby::LobbyScreen::Main;
            let path = app.assets.join("samples").join(name);
            app.open_sample(&path);
        }
        if let Ok(id) = std::env::var("SCRATCHJR_RUST_OPEN_PROJECT") {
            // Development helper for UI QA: open a project (or first) directly.
            let target = if id == "first" {
                app.lobby.projects.first().map(|p| p.id.clone())
            } else {
                Some(id)
            };
            if let Some(id) = target {
                app.lobby.screen = lobby::LobbyScreen::Main;
                app.open_project(&id);
            }
        }
        if std::env::var("SCRATCHJR_RUST_AUTORUN").is_ok() {
            if let Some(ed) = &mut app.editor {
                ed.qa_run_green_flag();
            }
        }
        app
    }

    fn install_fonts(&self, ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        // System Unicode fallback so the localized lobby/guide strings render
        // for CJK and Thai locales as well as Latin scripts.
        for candidate in [
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
        ] {
            if let Ok(bytes) = std::fs::read(candidate) {
                fonts.font_data.insert(
                    "unicode".into(),
                    std::sync::Arc::new(egui::FontData::from_owned(bytes)),
                );
                break;
            }
        }
        let has_unicode = fonts.font_data.contains_key("unicode");
        let fonts_dir = self.assets.join("assets/fonts");
        for (weight, family) in [
            ("400", "roboto"),
            ("500", "roboto-medium"),
            ("700", "roboto-bold"),
        ] {
            if let Ok(bytes) = std::fs::read(fonts_dir.join(format!("Roboto-{weight}.ttf"))) {
                register_font(&mut fonts, family, family, bytes, 0, has_unicode);
            }
        }
        for (file, family) in [("verdana.ttf", "verdana"), ("verdanab.ttf", "verdana-bold")] {
            if let Ok(bytes) = std::fs::read(fonts_dir.join(file)) {
                register_font(&mut fonts, family, family, bytes, 0, has_unicode);
            }
        }
        // Helvetica is a macOS system font; TTCollection faces 0 and 1 are
        // Helvetica Regular and Helvetica Bold.  Fall back to Arial if the
        // collection is unavailable.
        let helvetica = std::fs::read("/System/Library/Fonts/Helvetica.ttc").ok();
        if let Some(bytes) = helvetica {
            register_font(&mut fonts, "helvetica", "helvetica", bytes.clone(), 0, has_unicode);
            register_font(&mut fonts, "helvetica-bold", "helvetica-bold", bytes, 1, has_unicode);
        } else {
            for (candidate, family) in [
                ("/System/Library/Fonts/Supplemental/Arial.ttf", "helvetica"),
                (
                    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                    "helvetica-bold",
                ),
            ] {
                if let Ok(bytes) = std::fs::read(candidate) {
                    register_font(&mut fonts, family, family, bytes, 0, has_unicode);
                }
            }
        }
        ctx.set_fonts(fonts);
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.error = Some(msg.into());
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), self.started_at.elapsed().as_secs_f64()));
    }

    fn open_sample(&mut self, path: &Path) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.set_error(format!("Could not read sample: {e}"));
                return;
            }
        };
        let value: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                self.set_error(format!("Invalid sample project: {e}"));
                return;
            }
        };
        let wrapper = value
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or(value);
        let mut project = match crate::model::Project::from_wrapper(&wrapper) {
            Ok(p) => p,
            Err(e) => {
                self.set_error(format!("Could not open sample: {e}"));
                return;
            }
        };
        self.store.localize_sample_project(&mut project);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Sample")
            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '_', "_");
        let id = format!("sample_{stem}");
        self.recorder.cancel();
        let editor = editor::EditorState::new_look(
            id,
            project,
            &self.media,
            &self.store,
            &self.assets,
            Rc::clone(&self.audio),
        );
        self.editor = Some(Box::new(editor));
    }

    fn open_project(&mut self, id: &str) {
        match self.store.load_project(id) {
            Ok(project) => {
                self.audio
                    .borrow()
                    .set_project(Some(id.to_string()), Some(self.store.clone()));
                self.recorder.cancel();
                let editor = editor::EditorState::new(
                    id.to_string(),
                    project,
                    &self.media,
                    &self.store,
                    &self.assets,
                    Rc::clone(&self.audio),
                );
                self.editor = Some(Box::new(editor));
                self.lobby.selected = None;
            }
            Err(e) => self.set_error(format!("Could not open project: {e}")),
        }
    }

    pub fn back_to_lobby(&mut self) {
        self.recorder.cancel();
        if let Some(ed) = &mut self.editor {
            if let Err(e) = ed.shutdown(&self.store) {
                self.set_error(format!("Could not save project: {e}"));
                return;
            }
        }
        self.recorder.cancel();
        self.audio
            .borrow()
            .set_project(None, Some(self.store.clone()));
        self.editor = None;
        self.lobby.refresh(&self.store);
    }

    /// Draw the error dialog with the custom ScratchJr panel style and return
    /// true when the user dismisses it.
    fn draw_error_dialog(&mut self, painter: &Painter, view: View, input: &FrameInput) {
        let Some(msg) = self.error.clone() else {
            return;
        };
        if message_modal(painter, view, input, "Something went wrong", &msg) {
            self.error = None;
        }
    }

    /// Custom ScratchJr-style toast pill (replaces the default egui popup).
    fn draw_toast(&mut self, painter: &Painter, view: View, ctx: &egui::Context) {
        let Some((msg, at)) = self.toast.clone() else {
            return;
        };
        let elapsed = self.started_at.elapsed().as_secs_f64() - at;
        if elapsed > 3.2 {
            self.toast = None;
            return;
        }
        let tw = gfx::measure(ctx, view, &msg, 16.0, true).x;
        let w = (tw + 52.0).clamp(190.0, 780.0);
        let r = gfx::vrect((VW - w) * 0.5, VH - 64.0, w, 46.0);
        gfx::rounded_rect(
            painter,
            view,
            r.min.x,
            r.min.y + 4.0,
            r.width(),
            r.height(),
            21.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 90),
            None,
        );
        gfx::rounded_rect(
            painter,
            view,
            r.min.x,
            r.min.y,
            r.width(),
            r.height(),
            21.0,
            Color32::from_rgb(38, 67, 91),
            Some((2.0, Color32::from_rgb(70, 130, 181))),
        );
        gfx::rounded_rect(
            painter,
            view,
            r.min.x + 8.0,
            r.min.y + 3.0,
            r.width() - 16.0,
            15.0,
            8.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            None,
        );
        gfx::text(
            painter,
            view,
            r.center().x,
            r.center().y,
            gfx::Align2::CENTER_CENTER,
            &msg,
            16.0,
            Color32::WHITE,
            true,
        );
    }
}

fn register_font(
    fonts: &mut egui::FontDefinitions,
    family: &str,
    key: &str,
    bytes: Vec<u8>,
    index: u32,
    has_unicode: bool,
) {
    let mut fd = egui::FontData::from_owned(bytes);
    fd.index = index;
    fonts.font_data.insert(key.into(), std::sync::Arc::new(fd));
    let mut list: Vec<String> = vec![key.into(), "Ubuntu-Light".into(), "NotoEmoji-Regular".into()];
    if has_unicode {
        list.insert(1, "unicode".into());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(family.into()), list);
}

impl eframe::App for ScratchJrApp {
    fn on_exit(&mut self) {
        self.recorder.cancel();
        if let Some(ed) = &mut self.editor {
            if let Err(e) = ed.shutdown(&self.store) {
                eprintln!("ScratchJr Rust: could not save project on exit: {e}");
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Idle/hover frames stay coalesced to the 32 ms engine tick so merely
        // moving the mouse does not burn GPU.  While the primary button is
        // held (block drag, paint strokes, stage drags, page reorder) render
        // at up to 60 fps so the pointer-tracking interaction matches the
        // official browser app's smoothness.
        let pointer_down = ctx.input(|i| i.pointer.primary_down());
        let min_frame_interval = if pointer_down {
            std::time::Duration::from_millis(16)
        } else {
            std::time::Duration::from_millis(32)
        };
        let since_last = self.frame_start.elapsed();
        if since_last < min_frame_interval {
            std::thread::sleep(min_frame_interval - since_last);
        }
        self.frame_start = std::time::Instant::now();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(47, 42, 38)))
            .show(ctx, |ui| {
                let avail = ui.max_rect();
                let view = View::fit(avail);
                let response = ui.allocate_rect(avail, egui::Sense::click_and_drag());
                let painter = ui.painter_at(avail);
                painter.rect_filled(avail, 0.0, Color32::from_rgb(47, 42, 38));

                let (ptr, pressed, released, down, secondary, double, scroll_y) = ctx.input(|i| {
                    (
                        i.pointer.interact_pos().map(|p| view.to_virtual(p)),
                        i.pointer.primary_pressed(),
                        i.pointer.primary_released(),
                        i.pointer.primary_down(),
                        i.pointer.secondary_clicked(),
                        i.pointer
                            .button_double_clicked(egui::PointerButton::Primary),
                        i.raw_scroll_delta.y,
                    )
                });
                let mut keys = Vec::new();
                let mut text = String::new();
                ctx.input(|i| {
                    for ev in &i.events {
                        match ev {
                            egui::Event::Key {
                                key, pressed: true, ..
                            } => keys.push(*key),
                            egui::Event::Text(t) => text.push_str(t),
                            _ => {}
                        }
                    }
                });
                let input = FrameInput {
                    ptr,
                    pressed,
                    released,
                    down,
                    secondary_clicked: secondary,
                    double_clicked: double,
                    scroll_y,
                    keys,
                    text,
                    modifiers: ctx.input(|i| i.modifiers),
                };

                // An error dialog blocks interaction with the screen beneath it.
                let mut blocked_input;
                let screen_input = if self.error.is_some() {
                    blocked_input = input.clone();
                    blocked_input.ptr = None;
                    blocked_input.pressed = false;
                    blocked_input.released = false;
                    blocked_input.down = false;
                    blocked_input.secondary_clicked = false;
                    blocked_input.double_clicked = false;
                    blocked_input.keys.clear();
                    blocked_input.text.clear();
                    &blocked_input
                } else {
                    &input
                };
                let action;
                {
                    let mut env = UiEnv {
                        ctx,
                        tex: &mut self.tex,
                        audio: Rc::clone(&self.audio),
                        recorder: &mut self.recorder,
                        media: &self.media,
                        store: &self.store,
                        assets: &self.assets,
                    };
                    action = if let Some(editor) = &mut self.editor {
                        editor.ui(ui, &painter, view, screen_input, &response, &mut env)
                    } else {
                        self.lobby.ui(ui, &painter, view, screen_input, &mut env)
                    };
                }
                match action {
                    AppAction::None => {}
                    AppAction::OpenProject(id) => self.open_project(&id),
                    AppAction::OpenSample(path) => self.open_sample(&path),
                    AppAction::BackToLobby => self.back_to_lobby(),
                    AppAction::Error(msg) => self.set_error(msg),
                    AppAction::Toast(msg) => self.set_toast(msg),
                }
                self.draw_error_dialog(&painter, view, &input);
                self.draw_toast(&painter, view, ctx);
                let _ = response;
            });
        // Event-driven rendering: only ask for another frame when runtime
        // threads, timers, animations, or autosave require one. Idle lobby and
        // editor screens then sleep instead of redrawing at 60 fps.
        let mut delay: Option<std::time::Duration> = if let Some(editor) = &self.editor {
            editor.next_repaint_after()
        } else {
            self.lobby.next_repaint_after()
        };
        if let Some((_, at)) = &self.toast {
            let elapsed = self.started_at.elapsed().as_secs_f64() - *at;
            let remaining = (3.2 - elapsed).max(0.0);
            let d = std::time::Duration::from_secs_f64(remaining);
            delay = Some(delay.map_or(d, |cur| cur.min(d)));
        }
        if let Some(d) = delay {
            // `d` is the desired start-to-start frame interval. Measure how
            // long this frame has already taken and schedule only the
            // remainder; the eframe callback timer starts after the frame.
            let elapsed = self.frame_start.elapsed();
            request_repaint_after(ctx, d.saturating_sub(elapsed));
        }
    }
}

/// Shared modal helpers (custom-painted ScratchJr-style dialogs).
pub enum TextModalResult {
    Open,
    Submitted(String),
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModalButtonKind {
    Primary,
    Secondary,
    Destructive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModalDecision {
    Pending,
    Confirm,
    Cancel,
}

/// Full-screen translucent backdrop used by modal dialogs (original
/// `.modal-backdrop` black at ~80%).
pub fn modal_backdrop(painter: &Painter, view: View) {
    painter.rect_filled(
        view.canvas_rect(),
        0.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 190),
    );
}

/// Draw the original-style ScratchJr dialog chrome: drop shadow, pale body
/// with rounded corners, blue gradient header bar and centred white title.
pub fn modal_panel(painter: &Painter, view: View, x: f32, y: f32, w: f32, h: f32, title: &str) {
    // Soft drop shadow.
    for (i, a) in [(5.0f32, 45u8), (8.0, 28), (11.0, 16)] {
        gfx::rounded_rect(
            painter,
            view,
            x - 2.0,
            y + i * 0.55,
            w + 4.0,
            h + i * 0.25,
            22.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, a),
            None,
        );
    }
    // Pale dialog body.
    gfx::rounded_rect(
        painter,
        view,
        x,
        y,
        w,
        h,
        18.0,
        Color32::from_rgb(249, 249, 249),
        None,
    );
    // Blue header with the original ScratchJr toolbar gradient feel.
    let hh = 58.0;
    let blue = Color32::from_rgb(70, 130, 181);
    gfx::rounded_rect(painter, view, x, y, w, hh, 18.0, blue, None);
    gfx::rect(painter, view, x, y + 18.0, w, hh - 18.0, blue, None);
    gfx::rounded_rect(
        painter,
        view,
        x + 2.0,
        y + 1.0,
        w - 4.0,
        24.0,
        16.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 24),
        None,
    );
    // Thin highlight at the top edge and darker seam under the header.
    gfx::rounded_rect(
        painter,
        view,
        x + 10.0,
        y + 2.0,
        w - 20.0,
        2.0,
        1.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 70),
        None,
    );
    gfx::rect(
        painter,
        view,
        x + 1.0,
        y + hh,
        w - 2.0,
        2.0,
        Color32::from_rgb(47, 95, 132),
        None,
    );
    // Outer border.
    let rect = view.rect(x, y, w, h);
    painter.add(egui::Shape::rect_stroke(
        rect,
        egui::CornerRadius::same((18.0 * view.scale).round().clamp(0.0, 255.0) as u8),
        egui::Stroke::new(2.2 * view.scale, Color32::from_rgb(53, 93, 124)),
        egui::StrokeKind::Inside,
    ));
    // Title with subtle offset shadow.
    gfx::text(
        painter,
        view,
        x + w * 0.5,
        y + hh * 0.5 + 1.6,
        gfx::Align2::CENTER_CENTER,
        title,
        25.0,
        Color32::from_rgba_unmultiplied(26, 52, 74, 170),
        true,
    );
    gfx::text(
        painter,
        view,
        x + w * 0.5,
        y + hh * 0.5,
        gfx::Align2::CENTER_CENTER,
        title,
        25.0,
        Color32::WHITE,
        true,
    );
}

/// Draw a rounded ScratchJr pill button and return true on release-inside.
pub fn modal_button(
    painter: &Painter,
    view: View,
    pointer: Option<Pos2>,
    down: bool,
    released: bool,
    rect: Rect,
    label: &str,
    kind: ModalButtonKind,
) -> bool {
    let hovered = pointer.map(|p| gfx::hit(rect, p)).unwrap_or(false);
    let pressed = down && hovered;
    let (normal, hover, active, border, shadow) = match kind {
        ModalButtonKind::Primary => (
            Color32::from_rgb(40, 165, 218),
            Color32::from_rgb(64, 184, 232),
            Color32::from_rgb(29, 134, 180),
            Color32::from_rgb(23, 110, 150),
            Color32::from_rgb(18, 87, 119),
        ),
        ModalButtonKind::Secondary => (
            Color32::from_rgb(126, 142, 154),
            Color32::from_rgb(148, 163, 174),
            Color32::from_rgb(101, 117, 130),
            Color32::from_rgb(84, 98, 109),
            Color32::from_rgb(61, 73, 83),
        ),
        ModalButtonKind::Destructive => (
            Color32::from_rgb(217, 83, 79),
            Color32::from_rgb(231, 103, 99),
            Color32::from_rgb(184, 62, 59),
            Color32::from_rgb(154, 49, 46),
            Color32::from_rgb(113, 34, 32),
        ),
    };
    let face = if pressed {
        active
    } else if hovered {
        hover
    } else {
        normal
    };
    let dy = if pressed { 2.0 } else { 0.0 };
    // Bottom shadow/base.
    gfx::rounded_rect(
        painter,
        view,
        rect.min.x,
        rect.min.y + 4.0,
        rect.width(),
        rect.height(),
        15.0,
        shadow,
        None,
    );
    // Button face.
    gfx::rounded_rect(
        painter,
        view,
        rect.min.x,
        rect.min.y + dy,
        rect.width(),
        rect.height(),
        15.0,
        face,
        Some((2.0, border)),
    );
    // Glossy top highlight.
    gfx::rounded_rect(
        painter,
        view,
        rect.min.x + 5.0,
        rect.min.y + dy + 3.0,
        rect.width() - 10.0,
        rect.height() * 0.40,
        11.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 34),
        None,
    );
    gfx::text(
        painter,
        view,
        rect.center().x,
        rect.center().y + dy,
        gfx::Align2::CENTER_CENTER,
        label,
        19.0,
        Color32::WHITE,
        true,
    );
    released && hovered
}

/// Draw a text input field background in virtual coordinates.
pub fn modal_field_frame(painter: &Painter, view: View, rect: Rect) {
    gfx::rounded_rect(
        painter,
        view,
        rect.min.x,
        rect.min.y,
        rect.width(),
        rect.height(),
        16.0,
        Color32::from_rgb(255, 255, 255),
        Some((2.5, Color32::from_rgb(40, 165, 218))),
    );
    // Soft inner shadow at the top edge.
    gfx::rounded_rect(
        painter,
        view,
        rect.min.x + 4.0,
        rect.min.y + 3.0,
        rect.width() - 8.0,
        7.0,
        3.5,
        Color32::from_rgba_unmultiplied(0, 0, 0, 16),
        None,
    );
}

/// Place a frameless egui TextEdit inside a custom-painted field so keyboard
/// focus, caret, selection and clipboard continue to work.  Returns true when
/// Enter was pressed (single-line fields).
pub fn modal_text_edit(
    ctx: &egui::Context,
    view: View,
    field: Rect,
    id: &str,
    value: &mut String,
    font_size_v: f32,
    multiline: bool,
    center: bool,
) -> bool {
    let screen = view.vr(field);
    let scale = view.scale;
    let mut enter = false;
    egui::Area::new(egui::Id::new(format!("sj-modal-field-{id}")))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(66, 165, 221);
            ui.visuals_mut().selection.stroke.color = Color32::from_rgb(66, 165, 221);
            ui.allocate_ui_with_layout(
                egui::vec2(screen.width(), screen.height()),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add_space(10.0 * scale);
                    let w = (screen.width() - 20.0 * scale).max(20.0);
                    let h = if multiline {
                        (screen.height() - 10.0 * scale).max(20.0)
                    } else {
                        (30.0 * scale).max(18.0)
                    };
                    let font =
                        egui::FontId::new((font_size_v * scale).max(9.0), gfx::font_family(false));
                    let mut te = if multiline {
                        egui::TextEdit::multiline(value)
                    } else {
                        egui::TextEdit::singleline(value)
                    }
                    .id(egui::Id::new(format!("sj-modal-text-{id}")))
                    .frame(false)
                    .desired_width(w)
                    .font(font)
                    .text_color(Color32::from_rgb(45, 55, 65))
                    .margin(egui::Margin::symmetric(2, 2));
                    if center {
                        te = te.horizontal_align(egui::Align::Center);
                    }
                    te = te.vertical_align(egui::Align::Center);
                    let resp = ui.add_sized([w, h], te);
                    if !resp.has_focus() && ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
                        let end = value.chars().count();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(end),
                            )));
                        state.store(ui.ctx(), resp.id);
                    }
                    if !multiline {
                        enter = ui.input(|i| i.key_pressed(Key::Enter));
                    }
                },
            );
        });
    enter
}

/// Invisible egui text-input area placed over a custom-painted field.  Used by
/// the on-canvas text editor so the painted white box owns the look while egui
/// provides caret, selection, clipboard and IME editing.
#[allow(clippy::too_many_arguments)]
pub fn inline_text_edit(
    ctx: &egui::Context,
    view: View,
    field: Rect,
    id: &str,
    value: &mut String,
    font_size_v: f32,
    color: Color32,
    bold: bool,
    select_all: bool,
) {
    let screen = view.vr(field);
    let scale = view.scale;
    egui::Area::new(egui::Id::new(format!("sj-inline-field-{id}")))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(66, 165, 221);
            ui.visuals_mut().selection.stroke.color = Color32::from_rgb(66, 165, 221);
            ui.allocate_ui_with_layout(
                egui::vec2(screen.width(), screen.height()),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let pad = 2.0 * scale;
                    let w = (screen.width() - 2.0 * pad).max(20.0);
                    let h = (screen.height() - 2.0 * pad).max(18.0);
                    let font =
                        egui::FontId::new((font_size_v * scale).max(9.0), gfx::font_family(bold));
                    let te = egui::TextEdit::singleline(value)
                        .id(egui::Id::new(format!("sj-inline-text-{id}")))
                        .frame(false)
                        .desired_width(w)
                        .font(font)
                        .text_color(color)
                        .horizontal_align(egui::Align::Center)
                        .vertical_align(egui::Align::Center)
                        .margin(egui::Margin::symmetric(2, 2));
                    let resp = ui.add_sized([w, h], te);
                    if !resp.has_focus() && ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
                        let end = value.chars().count();
                        if select_all {
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(end),
                                )));
                        } else {
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(
                                    egui::text::CCursor::new(end),
                                )));
                        }
                        state.store(ui.ctx(), resp.id);
                    }
                },
            );
        });
}

/// Custom-painted ScratchJr-style single-line text prompt.
pub fn text_input_modal(
    painter: &Painter,
    view: View,
    input: &FrameInput,
    ctx: &egui::Context,
    id: &str,
    title: &str,
    hint: &str,
    value: &mut String,
    ok_label: &str,
    _cancel_label: &str,
) -> TextModalResult {
    let mut result = TextModalResult::Open;
    let w = 480.0;
    let h = 262.0;
    let x = (VW - w) * 0.5;
    let y = (VH - h) * 0.5;
    modal_backdrop(painter, view);
    modal_panel(painter, view, x, y, w, h, title);
    gfx::text(
        painter,
        view,
        x + w * 0.5,
        y + 92.0,
        gfx::Align2::CENTER_CENTER,
        hint,
        19.0,
        Color32::from_rgb(70, 82, 92),
        false,
    );
    let field = gfx::vrect(x + 42.0, y + 114.0, w - 84.0, 52.0);
    modal_field_frame(painter, view, field);
    let enter = modal_text_edit(ctx, view, field, id, value, 22.0, false, true);
    let bw = 138.0;
    let bh = 48.0;
    let by = y + 188.0;
    let cancel_r = gfx::vrect(x + w * 0.5 - bw - 12.0, by, bw, bh);
    let ok_r = gfx::vrect(x + w * 0.5 + 12.0, by, bw, bh);
    let cancel = modal_button(
        painter,
        view,
        input.ptr,
        input.down,
        input.released,
        cancel_r,
        "Cancel",
        ModalButtonKind::Secondary,
    );
    let ok = modal_button(
        painter,
        view,
        input.ptr,
        input.down,
        input.released,
        ok_r,
        ok_label,
        ModalButtonKind::Primary,
    );
    if ok || enter {
        result = TextModalResult::Submitted(value.trim().to_string());
    } else if cancel || input.key_pressed(Key::Escape) {
        result = TextModalResult::Cancelled;
    }
    result
}

/// Custom-painted confirmation dialog (delete project/sprite etc.).
pub fn confirm_modal(
    painter: &Painter,
    view: View,
    input: &FrameInput,
    title: &str,
    message: &str,
    confirm_label: &str,
    destructive: bool,
) -> ModalDecision {
    let w = 520.0;
    let h = 278.0;
    let x = (VW - w) * 0.5;
    let y = (VH - h) * 0.5;
    modal_backdrop(painter, view);
    modal_panel(painter, view, x, y, w, h, title);
    let _ = gfx::text_wrapped(
        painter,
        view,
        x + w * 0.5,
        y + 132.0,
        gfx::Align2::CENTER_CENTER,
        message,
        20.0,
        Color32::from_rgb(70, 82, 92),
        false,
        w - 88.0,
        6.0,
    );
    let bw = 144.0;
    let bh = 48.0;
    let by = y + 206.0;
    let cancel_r = gfx::vrect(x + w * 0.5 - bw - 12.0, by, bw, bh);
    let ok_r = gfx::vrect(x + w * 0.5 + 12.0, by, bw, bh);
    let cancel = modal_button(
        painter,
        view,
        input.ptr,
        input.down,
        input.released,
        cancel_r,
        "Cancel",
        ModalButtonKind::Secondary,
    );
    let ok = modal_button(
        painter,
        view,
        input.ptr,
        input.down,
        input.released,
        ok_r,
        confirm_label,
        if destructive {
            ModalButtonKind::Destructive
        } else {
            ModalButtonKind::Primary
        },
    );
    if ok {
        ModalDecision::Confirm
    } else if cancel || input.key_pressed(Key::Escape) {
        ModalDecision::Cancel
    } else {
        ModalDecision::Pending
    }
}

/// Simple custom message dialog with a single OK button (errors).
pub fn message_modal(
    painter: &Painter,
    view: View,
    input: &FrameInput,
    title: &str,
    message: &str,
) -> bool {
    let w = 520.0;
    let h = 258.0;
    let x = (VW - w) * 0.5;
    let y = (VH - h) * 0.5;
    modal_backdrop(painter, view);
    modal_panel(painter, view, x, y, w, h, title);
    let _ = gfx::text_wrapped(
        painter,
        view,
        x + w * 0.5,
        y + 126.0,
        gfx::Align2::CENTER_CENTER,
        message,
        19.0,
        Color32::from_rgb(70, 82, 92),
        false,
        w - 88.0,
        6.0,
    );
    let bw = 148.0;
    let bh = 48.0;
    let r = gfx::vrect(x + (w - bw) * 0.5, y + 194.0, bw, bh);
    let ok = modal_button(
        painter,
        view,
        input.ptr,
        input.down,
        input.released,
        r,
        "OK",
        ModalButtonKind::Primary,
    );
    ok || input.key_pressed(Key::Enter) || input.key_pressed(Key::Escape)
}

/// Draw the dark dimming layer used behind modal overlays when drawn on the
/// custom canvas.
pub fn dim_layer(painter: &egui::Painter, view: View, alpha: u8) {
    painter.rect_filled(
        view.canvas_rect(),
        0.0,
        Color32::from_rgba_premultiplied(0, 0, 0, alpha),
    );
}

pub const VIRTUAL_SIZE: (f32, f32) = (VW, VH);
pub type ScreenRect = Rect;
