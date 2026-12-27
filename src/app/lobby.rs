//! Project chooser ("lobby") screen: Startup splash / usage / Start landing,
//! Home, Samples, Guide (About / Interface / Paint / Blocks) and language
//! Settings, matching the official ScratchJr Desktop application.

use super::gfx::{self, Align2, View};
use super::{AppAction, FrameInput, UiEnv};
use crate::model::Project;
use crate::storage::{AppStore, StoredProject};
use eframe::egui::{pos2, Color32, Painter, Rect};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

const BLUE: Color32 = Color32::from_rgb(53, 168, 224);
const HOME: Color32 = Color32::from_rgb(249, 167, 55);
const HOME_SHADOW: Color32 = Color32::from_rgb(193, 129, 52);
const HELP_BLUE: Color32 = Color32::from_rgb(53, 168, 224);
const HELP_SHADOW: Color32 = Color32::from_rgb(15, 134, 181);
const CREAM: Color32 = Color32::from_rgb(232, 227, 202);
const INK: Color32 = Color32::from_rgb(53, 94, 124);
const ORANGE_TEXT: Color32 = Color32::from_rgb(193, 129, 52);

const LOCALES: &[(&str, &str)] = &[
    ("Català", "ca"),
    ("Deutsch", "de"),
    ("English", "en"),
    ("Español", "es"),
    ("Français", "fr"),
    ("Italiano", "it"),
    ("Nederlands", "nl"),
    ("Português", "pt"),
    ("Svenska", "sv"),
    ("ไทย", "th"),
    ("日本語", "ja"),
    ("简体中文", "zh-cn"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LobbyTab {
    Home,
    Samples,
    Guide,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GuideTab {
    About,
    Interface,
    Paint,
    Blocks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LobbyScreen {
    Splash,
    Usage,
    Start,
    Main,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartAction {
    None,
    Home,
    Settings,
    Help,
}

#[derive(Clone, Debug)]
struct HoldState {
    id: String,
    started: Instant,
    triggered: bool,
    start_pos: (f32, f32),
}

pub struct LobbyState {
    pub projects: Vec<StoredProject>,
    pub previews: HashMap<String, Project>,
    pub selected: Option<String>,
    pub(crate) tab: LobbyTab,
    guide_tab: GuideTab,
    guide_scroll: f32,
    guide_max_scroll: f32,
    guide_hotspot: usize,
    scroll_y: f32,
    hold: Option<HoldState>,
    pub(crate) screen: LobbyScreen,
    launched_at: Instant,
    usage_answered: bool,
    after_usage: bool,
    tutorial: bool,
    language: String,
    strings: HashMap<String, String>,
}

impl Default for LobbyState {
    fn default() -> Self {
        Self {
            projects: Vec::new(),
            previews: HashMap::new(),
            selected: None,
            tab: LobbyTab::Home,
            guide_tab: GuideTab::About,
            guide_scroll: 0.0,
            guide_max_scroll: 0.0,
            guide_hotspot: 0,
            scroll_y: 0.0,
            hold: None,
            screen: LobbyScreen::Splash,
            launched_at: Instant::now(),
            usage_answered: false,
            after_usage: false,
            tutorial: false,
            language: "en".into(),
            strings: HashMap::new(),
        }
    }
}

impl LobbyState {
    /// Load persistent lobby preferences and the active localization table.
    pub fn init(&mut self, store: &AppStore, assets: &Path) {
        let prefs_path = store.root().join("lobby_prefs.json");
        let prefs: serde_json::Value = std::fs::read_to_string(&prefs_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        self.usage_answered = prefs
            .get("usage_answered")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        self.language = prefs
            .get("language")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("en")
            .to_string();
        self.load_locale(assets);
        self.launched_at = Instant::now();
        self.screen = if std::env::var("SCRATCHJR_RUST_SKIP_SPLASH").is_ok() {
            LobbyScreen::Start
        } else {
            LobbyScreen::Splash
        };
        if let Ok(place) = std::env::var("SCRATCHJR_RUST_LOBBY_PLACE") {
            // Development helper for opening a lobby tab directly (used by UI QA).
            if place != "start" {
                self.screen = LobbyScreen::Main;
                self.tab = match place.as_str() {
                    "samples" => LobbyTab::Samples,
                    "guide" => LobbyTab::Guide,
                    "settings" => LobbyTab::Settings,
                    _ => LobbyTab::Home,
                };
            }
        }
        if let Ok(sub) = std::env::var("SCRATCHJR_RUST_GUIDE_TAB") {
            self.guide_tab = match sub.as_str() {
                "interface" => GuideTab::Interface,
                "paint" => GuideTab::Paint,
                "blocks" => GuideTab::Blocks,
                _ => GuideTab::About,
            };
        }
        self.after_usage = false;
        self.tutorial = false;
        self.selected = None;
        self.hold = None;
        self.scroll_y = 0.0;
        self.guide_scroll = 0.0;
        self.guide_max_scroll = 0.0;
        self.guide_hotspot = 0;
    }

    fn save_prefs(&self, store: &AppStore) {
        let prefs = serde_json::json!({
            "usage_answered": self.usage_answered,
            "language": self.language,
        });
        if let Ok(text) = serde_json::to_string_pretty(&prefs) {
            let _ = std::fs::write(store.root().join("lobby_prefs.json"), text);
        }
    }

    fn load_locale(&mut self, assets: &Path) {
        let read = |code: &str| -> HashMap<String, String> {
            let path = assets.join("localizations").join(format!("{code}.json"));
            std::fs::read_to_string(path)
                .ok()
                .and_then(|s| serde_json::from_str::<HashMap<String, serde_json::Value>>(&s).ok())
                .map(|m| {
                    m.into_iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut map = read("en");
        if self.language != "en" {
            map.extend(read(&self.language));
        }
        self.strings = map;
    }

    fn t(&self, key: &str) -> String {
        let raw = self
            .strings
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string());
        strip_html(&raw)
    }

    pub fn refresh(&mut self, store: &AppStore) {
        match store.list_projects() {
            Ok(list) => self.projects = list,
            Err(_) => self.projects.clear(),
        }
        let ids: std::collections::HashSet<String> =
            self.projects.iter().map(|p| p.id.clone()).collect();
        self.previews.retain(|id, _| ids.contains(id));
        for p in &self.projects {
            if !self.previews.contains_key(&p.id) {
                if let Ok(project) = store.load_project(&p.id) {
                    self.previews.insert(p.id.clone(), project);
                }
            }
        }
        if let Some(sel) = &self.selected {
            if !ids.contains(sel) {
                self.selected = None;
            }
        }
    }

    fn tile_rect_at(slot: usize, scroll: f32) -> Rect {
        let col = slot % 4;
        let row = slot / 4;
        gfx::vrect(
            62.0 + col as f32 * 222.0,
            131.0 + row as f32 * 205.0 - scroll,
            222.0,
            200.0,
        )
    }

    fn frame_rect(tile: Rect) -> Rect {
        gfx::vrect(tile.min.x, tile.min.y, 222.0, 165.0)
    }

    fn delete_badge_rect(tile: Rect) -> Rect {
        gfx::vrect(tile.min.x + 6.0, tile.min.y + 6.0, 40.0, 40.0)
    }

    fn preview_rect(tile: Rect) -> Rect {
        gfx::vrect(tile.min.x + 5.0, tile.min.y + 14.0, 192.0, 144.0)
    }

    fn tab_rect(tab: LobbyTab) -> Rect {
        match tab {
            LobbyTab::Home => gfx::vrect(246.0, 0.0, 123.0, 83.0),
            LobbyTab::Samples => gfx::vrect(370.0, 0.0, 124.0, 83.0),
            LobbyTab::Settings => gfx::vrect(782.0, 0.0, 123.0, 83.0),
            LobbyTab::Guide => gfx::vrect(906.0, 0.0, 123.0, 83.0),
        }
    }

    fn home_max_scroll(&self) -> f32 {
        let slots = self.projects.len() + 1;
        let rows = slots.div_ceil(4);
        (131.0 + rows as f32 * 205.0 - 768.0 + 8.0).max(0.0)
    }

    /// Next scheduled repaint, or None when the lobby is static and idle.
    pub(crate) fn next_repaint_after(&self) -> Option<Duration> {
        let mut delay: Option<Duration> = None;
        let mut set = |d: Duration| {
            delay = Some(delay.map_or(d, |cur: Duration| cur.min(d)));
        };
        // Splash, usage and Start screens animate the blue rays; the project
        // chooser tabs are static and event-driven.
        if self.screen != LobbyScreen::Main {
            // The blue rays rotate slowly (36° over 8 s); 20 fps is visually
            // smooth and avoids a full-window redraw every 32 ms on the
            // static start/splash screens.
            set(Duration::from_millis(50));
        }
        if let Some(h) = &self.hold {
            if !h.triggered {
                let elapsed = h.started.elapsed();
                if elapsed < Duration::from_millis(500) {
                    set(Duration::from_millis(500) - elapsed);
                }
            }
        }
        delay
    }

    pub fn ui(
        &mut self,
        ui: &mut eframe::egui::Ui,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) -> AppAction {
        let _ = ui;
        let mut action = AppAction::None;
        let elapsed = self.launched_at.elapsed();

        // Startup: 3 second credits splash (not dismissible), then the
        // one-time usage question, then the Start landing screen.
        if self.screen == LobbyScreen::Splash {
            self.draw_splash(painter, view, env, elapsed);
            if elapsed >= Duration::from_millis(3000) {
                self.screen = if self.usage_answered {
                    LobbyScreen::Start
                } else {
                    LobbyScreen::Usage
                };
            }
            return action;
        }
        if self.screen == LobbyScreen::Usage {
            if self.ui_usage(painter, view, input, env, elapsed) {
                self.screen = LobbyScreen::Start;
            }
            return action;
        }
        if self.screen == LobbyScreen::Start {
            match self.ui_start(painter, view, input, env, elapsed) {
                StartAction::None => {}
                StartAction::Home => {
                    self.screen = LobbyScreen::Main;
                    self.tab = LobbyTab::Home;
                    self.scroll_y = 0.0;
                    self.refresh(env.store);
                }
                StartAction::Settings => {
                    self.screen = LobbyScreen::Main;
                    self.tab = LobbyTab::Settings;
                }
                StartAction::Help => self.tutorial = true,
            }
            return action;
        }

        if self.tutorial {
            self.ui_tutorial(painter, view, input, env);
            return action;
        }

        // Lobby logo returns to the blue Start landing screen.
        if input.released {
            if let Some(p) = input.ptr {
                if gfx::hit(gfx::vrect(13.0, 2.0, 220.0, 77.0), p) {
                    self.screen = LobbyScreen::Start;
                    self.tutorial = false;
                    env.play_ui_sound("tap.wav");
                    return action;
                }
                for tab in [
                    LobbyTab::Home,
                    LobbyTab::Samples,
                    LobbyTab::Guide,
                    LobbyTab::Settings,
                ] {
                    if gfx::hit(Self::tab_rect(tab), p) && self.tab != tab {
                        self.tab = tab;
                        self.hold = None;
                        self.guide_scroll = 0.0;
                        env.play_ui_sound("tap.wav");
                    }
                }
            }
        }

        self.draw_chrome(painter, view, env);
        match self.tab {
            LobbyTab::Home => self.ui_home(painter, view, input, env, &mut action),
            LobbyTab::Samples => self.ui_samples(painter, view, input, env, &mut action),
            LobbyTab::Guide => self.ui_guide(painter, view, input, env),
            LobbyTab::Settings => self.ui_settings(painter, view, input, env),
        }
        action
    }

    // -----------------------------------------------------------------
    // Splash, usage prompt, and Start landing
    // -----------------------------------------------------------------
    fn draw_blue_rays(&self, painter: &Painter, view: View, env: &mut UiEnv, elapsed: Duration) {
        painter.rect_filled(view.canvas_rect(), 0.0, BLUE);
        let angle = if elapsed >= Duration::from_millis(250) {
            let t = (elapsed - Duration::from_millis(250)).as_secs_f64() % 8.0;
            (t / 8.0) as f32 * 36.0
        } else {
            0.0
        };
        let path = env.assets.join("assets/start/rays.png");
        if let Some(tex) = env
            .tex
            .get_file(env.ctx, "builtin:assets/start/rays.png", &path, 2.0)
        {
            gfx::image_v_rotated(
                painter,
                view,
                tex,
                512.0,
                245.76,
                1228.8,
                1228.8,
                angle,
                Color32::WHITE,
            );
        } else {
            let _ = env.draw_builtin(
                painter,
                view,
                "assets/start/rays.png",
                0.0,
                0.0,
                1024.0,
                768.0,
                Color32::WHITE,
            );
        }
    }

    fn draw_funky(
        &self,
        painter: &Painter,
        view: View,
        env: &mut UiEnv,
        rel: &str,
        box_x: f32,
        y: f32,
        height: f32,
        align_left: bool,
    ) {
        let path = env.assets.join(rel);
        let key = format!("builtin:{rel}");
        if let Some(tex) = env.tex.get_file(env.ctx, &key, &path, 2.0) {
            gfx::draw_aspect_height(painter, view, tex, box_x, 1024.0, y, height, align_left, Color32::WHITE);
        }
    }

    fn draw_splash(&self, painter: &Painter, view: View, env: &mut UiEnv, elapsed: Duration) {
        self.draw_blue_rays(painter, view, env, elapsed);
        // Purple top 7% / left 15% / height 26%.
        self.draw_funky(
            painter,
            view,
            env,
            "assets/start/FunkyPurple.svg",
            153.6,
            53.76,
            199.68,
            true,
        );
        // Red top -18% / left 65% / height 54%.
        self.draw_funky(
            painter,
            view,
            env,
            "assets/start/FunkyRed.svg",
            665.6,
            -138.24,
            414.72,
            true,
        );
        // Credits ground artwork (bottom 400px) and credits text (bottom 10px,
        // height 350px, stretched full width as in the reference CSS).
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/start/bottom.png",
            0.0,
            368.0,
            1024.0,
            400.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/start/creditsText.png",
            0.0,
            408.0,
            1024.0,
            350.0,
            Color32::WHITE,
        );
        // Blue character sits above the credits (z-index 21).
        self.draw_funky(
            painter,
            view,
            env,
            "assets/start/FunkyBlue.svg",
            890.88,
            353.28,
            176.64,
            true,
        );
    }

    fn ui_usage(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        elapsed: Duration,
    ) -> bool {
        self.draw_blue_rays(painter, view, env, elapsed);
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/start/bottom.png",
            0.0,
            368.0,
            1024.0,
            400.0,
            Color32::WHITE,
        );
        // Question: white, 5em (65px), medium, centered, top 15%, width 60%.
        gfx::text_wrapped_family(
            painter,
            view,
            512.0,
            118.0,
            Align2::CENTER_TOP,
            &self.t("USAGE_QUESTION"),
            65.0,
            Color32::WHITE,
            true,
            614.0,
            2.0,
            "roboto-medium",
        );

        let buttons: [(&str, &str, f32, f32); 3] = [
            ("USAGE_SCHOOL", "assets/start/schoolIcon.svg", 174.08, 230.4),
            ("USAGE_HOME", "assets/start/homeIcon.svg", 430.08, 230.4),
            ("USAGE_OTHER", "assets/start/otherIcon.svg", 686.08, 168.96),
        ];
        let mut chosen = false;
        for (key, icon, x, h) in buttons {
            let r = gfx::vrect(x, 345.6, 174.08, h);
            let hot = input.ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
            let path = env.assets.join(icon);
            let ikey = format!("builtin:{icon}");
            if let Some(tex) = env.tex.get_file(env.ctx, &ikey, &path, 2.0) {
                gfx::draw_aspect_height(painter, view, tex, x + 5.22, 174.08, 345.6, 174.08, false, Color32::WHITE);
            }
            gfx::text_family(
                painter,
                view,
                r.center().x,
                345.6 + 174.08 + 13.0,
                Align2::CENTER_CENTER,
                &self.t(key),
                26.0,
                Color32::from_rgb(153, 153, 153),
                false,
                "roboto",
            );
            if hot && input.released {
                chosen = true;
            }
        }
        let nr = gfx::vrect(256.0, 691.2, 512.0, 115.2);
        let hot_no = input.ptr.map(|p| gfx::hit(nr, p)).unwrap_or(false);
        gfx::text_family(
            painter,
            view,
            512.0,
            691.2 + 12.0,
            Align2::CENTER_TOP,
            &self.t("USAGE_NONE"),
            23.4,
            BLUE,
            false,
            "roboto",
        );
        if hot_no && input.released {
            chosen = true;
        }
        if chosen {
            self.usage_answered = true;
            self.after_usage = true;
            self.save_prefs(env.store);
            env.play_ui_sound("entertap.wav");
        }
        chosen
    }

    fn ui_start(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        elapsed: Duration,
    ) -> StartAction {
        self.draw_blue_rays(painter, view, env, elapsed);
        // Official Start screen keeps the ScratchJr logo visible by default;
        // only the first-run usage question hides it.
        self.draw_funky(
            painter,
            view,
            env,
            "assets/start/ScratchJrLogo.svg",
            0.0,
            199.68,
            122.88,
            false,
        );
        let ptr = input.ptr;
        let house = gfx::vrect(245.76, 499.2, 174.08, 168.96);
        let help = gfx::vrect(604.16, 499.2, 174.08, 168.96);
        let gear = gfx::vrect(939.0, 10.0, 60.0, 60.0);
        let mut out = StartAction::None;
        let draw_button = |env: &mut UiEnv,
                           painter: &Painter,
                           view: View,
                           r: Rect,
                           on: &str,
                           off: &str,
                           hot: bool| {
            let rel = if hot { off } else { on };
            let path = env.assets.join(rel);
            let key = format!("builtin:{rel}");
            if let Some(tex) = env.tex.get_file(env.ctx, &key, &path, 2.0) {
                gfx::draw_aspect_height(painter, view, tex, r.min.x, r.width(), r.min.y, r.height(), false, Color32::WHITE);
            }
        };
        let hh = ptr.map(|p| gfx::hit(house, p)).unwrap_or(false);
        let hh2 = ptr.map(|p| gfx::hit(help, p)).unwrap_or(false);
        let gh = ptr.map(|p| gfx::hit(gear, p)).unwrap_or(false);
        draw_button(env, painter, view, house, "assets/start/houseOn.svg", "assets/start/houseOff.svg", hh && input.down);
        draw_button(env, painter, view, help, "assets/start/helpOn.svg", "assets/start/helpOff.svg", hh2 && input.down);
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/gearOff.svg",
            939.0,
            10.0,
            60.0,
            60.0,
            Color32::WHITE,
        );
        if input.released {
            if hh {
                env.play_ui_sound("tap.wav");
                out = StartAction::Home;
            } else if hh2 {
                env.play_ui_sound("tap.wav");
                out = StartAction::Help;
            } else if gh {
                env.play_ui_sound("tap.wav");
                out = StartAction::Settings;
            }
        }
        out
    }

    fn ui_tutorial(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        painter.rect_filled(view.canvas_rect(), 0.0, Color32::from_rgb(51, 51, 51));
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/poster.png",
            112.0,
            83.7,
            800.0,
            600.0,
            Color32::WHITE,
        );
        // Play overlay (video controls equivalent).
        let play = gfx::vrect(452.0, 323.7, 120.0, 120.0);
        gfx::circle(
            painter,
            view,
            play.center().x,
            play.center().y,
            60.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 110),
            Some((3.0, Color32::WHITE)),
        );
        let tri = vec![
            view.pt(488.0, 353.7),
            view.pt(548.0, 383.7),
            view.pt(488.0, 413.7),
        ];
        painter.add(eframe::egui::Shape::convex_polygon(
            tri,
            Color32::WHITE,
            eframe::egui::Stroke::NONE,
        ));
        let close = gfx::vrect(945.0, 0.0, 79.0, 79.0);
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/paint/cameraExit.svg",
            945.0,
            0.0,
            79.0,
            79.0,
            Color32::WHITE,
        );
        if input.released {
            if let Some(p) = input.ptr {
                if gfx::hit(close, p) {
                    self.tutorial = false;
                    env.play_ui_sound("tap.wav");
                } else if gfx::hit(play, p) {
                    let _ = std::process::Command::new("open")
                        .arg(env.assets.join("assets/lobby/intro.mp4"))
                        .spawn();
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // Home tab
    // -----------------------------------------------------------------
    fn ui_home(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        action: &mut AppAction,
    ) {
        let max_scroll = self.home_max_scroll();
        let ptr = input.ptr;
        let body = gfx::vrect(0.0, 131.0, 1024.0, 637.0);

        if let Some(p) = ptr {
            if input.scroll_y.abs() > 0.0 && p.y >= 131.0 {
                self.scroll_y = (self.scroll_y - input.scroll_y * 0.65).clamp(0.0, max_scroll);
            }
        }
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
        let total_slots = self.projects.len() + 1;

        // Long-press a project tile for 500 ms to reveal its red X.  Moving
        // more than 20 px cancels the gesture.
        if input.pressed {
            self.hold = None;
            if let Some(p) = ptr {
                if gfx::hit(body, p) {
                    for slot in 1..total_slots {
                        let tile = Self::tile_rect_at(slot, self.scroll_y);
                        if gfx::hit(tile, p) {
                            if let Some(proj) = self.projects.get(slot - 1) {
                                self.hold = Some(HoldState {
                                    id: proj.id.clone(),
                                    started: Instant::now(),
                                    triggered: false,
                                    start_pos: (p.x, p.y),
                                });
                            }
                            break;
                        }
                    }
                }
            }
        }
        if let Some(h) = &mut self.hold {
            if let Some(p) = ptr {
                if (p.x - h.start_pos.0).abs() > 20.0 || (p.y - h.start_pos.1).abs() > 20.0 {
                    self.hold = None;
                }
            }
        }
        if let Some(h) = &mut self.hold {
            if !h.triggered && h.started.elapsed() >= Duration::from_millis(500) {
                h.triggered = true;
                env.play_ui_sound("tap.wav");
            }
        }
        let hold_triggered = self.hold.as_ref().map(|h| h.triggered).unwrap_or(false);
        let hold_id = self.hold.as_ref().map(|h| h.id.clone());

        let mut open_slot: Option<usize> = None;
        let mut delete_hold_id: Option<String> = None;
        if input.released {
            if let Some(p) = ptr {
                if hold_triggered {
                    if let Some(hid) = &hold_id {
                        if let Some(slot) = self
                            .projects
                            .iter()
                            .position(|pr| &pr.id == hid)
                            .map(|i| i + 1)
                        {
                            let tile = Self::tile_rect_at(slot, self.scroll_y);
                            if gfx::hit(Self::delete_badge_rect(tile), p) {
                                delete_hold_id = Some(hid.clone());
                            }
                        }
                    }
                } else if gfx::hit(body, p) {
                    for slot in 0..total_slots {
                        let tile = Self::tile_rect_at(slot, self.scroll_y);
                        if gfx::hit(tile, p) {
                            open_slot = Some(slot);
                            break;
                        }
                    }
                }
            }
        }
        if input.released || !input.down {
            self.hold = None;
        }

        // Draw tiles clipped below the orange title band.
        let clip = gfx::clip_painter(painter, view, body);
        let new_tile = Self::tile_rect_at(0, self.scroll_y);
        self.draw_new_tile(&clip, view, env, new_tile);
        for slot in 1..total_slots {
            let Some(proj) = self.projects.get(slot - 1) else {
                break;
            };
            let tile = Self::tile_rect_at(slot, self.scroll_y);
            if tile.max.y < 131.0 || tile.min.y > 768.0 {
                continue;
            }
            let show_delete = hold_id.as_deref() == Some(proj.id.as_str()) && hold_triggered;
            self.draw_project_tile(&clip, view, env, proj, tile, show_delete);
        }

        if let Some(id) = delete_hold_id {
            match env.store.delete_project(&id) {
                Ok(()) => {
                    self.hold = None;
                    env.play_ui_sound("cut.wav");
                    self.refresh(env.store);
                }
                Err(e) => *action = AppAction::Error(e),
            }
            return;
        }
        if let Some(slot) = open_slot {
            if slot == 0 {
                let prefix = self.t("NEW_PROJECT_PREFIX");
                let prefix = if prefix.trim().is_empty() {
                    "Project ".to_string()
                } else {
                    prefix
                };
                let name = self.next_project_name(&prefix);
                match env.store.create_project(&name) {
                    Ok((id, _)) => {
                        env.play_ui_sound("keydown.wav");
                        self.refresh(env.store);
                        *action = AppAction::OpenProject(id);
                    }
                    Err(e) => *action = AppAction::Error(e),
                }
            } else if let Some(p) = self.projects.get(slot - 1) {
                env.play_ui_sound("keydown.wav");
                *action = AppAction::OpenProject(p.id.clone());
            }
        }
    }

    fn next_project_name(&self, prefix: &str) -> String {
        let existing: std::collections::HashSet<&str> =
            self.projects.iter().map(|p| p.name.as_str()).collect();
        let prefix = prefix.trim_end();
        let mut n = 1;
        loop {
            let candidate = format!("{prefix} {n}");
            if !existing.contains(candidate.as_str()) {
                return candidate;
            }
            n += 1;
        }
    }

    // -----------------------------------------------------------------
    // Samples tab
    // -----------------------------------------------------------------
    fn ui_samples(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        action: &mut AppAction,
    ) {
        // "Show me how" play graphic below the blue header bands.
        let play = gfx::vrect(362.0, 176.0, 300.0, 150.0);
        let play_hot = input.ptr.map(|p| gfx::hit(play, p)).unwrap_or(false);
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/movielaunch.svg",
            362.0,
            176.0,
            300.0,
            150.0,
            Color32::WHITE,
        );
        if play_hot && input.released {
            env.play_ui_sound("tap.wav");
            self.tutorial = true;
            return;
        }

        let samples: Vec<String> = env.media.samples.clone();
        let rotations = [-1.0f32, 0.5, -0.7, 0.2, -1.0, 0.6, -0.3, 1.0];
        let mut clicked: Option<usize> = None;
        for (i, sample) in samples.iter().enumerate() {
            let col = i % 4;
            let row = i / 4;
            let x = 36.864 + col as f32 * 237.568 + 2.0;
            let y = 82.944 + 253.08 + 8.0 + row as f32 * 215.04;
            let tile = gfx::vrect(x, y, 237.568, 199.3);
            let hot = input.ptr.map(|p| gfx::hit(tile, p)).unwrap_or(false);

            let thumb_h = tile.height() * 0.78;
            let cx = tile.min.x + tile.width() * 0.5;
            let thumb_cy = tile.min.y + thumb_h * 0.5;
            let ang = rotations[i % rotations.len()];

            // Outer wood frame (100% of the .thumb box).
            let wf_path = env.assets.join("assets/lobby/woodframe.svg");
            if let Some(tex) = env.tex.get_file(
                env.ctx,
                "builtin:assets/lobby/woodframe.svg",
                &wf_path,
                2.0,
            ) {
                let aspect = if tex.logical_h > 0.0 {
                    tex.logical_w / tex.logical_h
                } else {
                    1.0
                };
                let w = thumb_h * aspect;
                gfx::image_v_rotated(painter, view, tex, cx, thumb_cy, w, thumb_h, ang, Color32::WHITE);
            }
            // Sample preview inside the frame (background-size auto 89%).
            let img_rel = sample.trim_end_matches(".txt").to_string() + ".png";
            let img_path = env.assets.join(&img_rel);
            let img_key = format!("builtin:{img_rel}");
            if let Some(tex) = env.tex.get_file(env.ctx, &img_key, &img_path, 2.0) {
                let aspect = if tex.logical_h > 0.0 {
                    tex.logical_w / tex.logical_h
                } else {
                    1.0
                };
                let h = thumb_h * 0.89;
                let w = h * aspect;
                gfx::image_v_rotated(painter, view, tex, cx, thumb_cy, w, h, ang, Color32::WHITE);
            }

            // Title sits below the thumbnail in 19.2px bold #C18134.
            let base = Path::new(sample)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Sample");
            let display = match base {
                "Underthesea" => "Under the sea",
                "AnimalRace" => "Animal Race",
                "QuickIntro" => "Quick Intro",
                other => other,
            };
            let title_key = format!("SAMPLE_{display}");
            let raw_title = self
                .strings
                .get(&title_key)
                .cloned()
                .unwrap_or_else(|| display.to_string());
            let title = ellipsize(env.ctx, view, &raw_title, 19.2, true, "roboto", tile.width());
            gfx::text_family(
                painter,
                view,
                tile.center().x,
                tile.min.y + thumb_h + 5.0,
                Align2::CENTER_TOP,
                &title,
                19.2,
                ORANGE_TEXT,
                true,
                "roboto",
            );
            if hot && input.released {
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            if let Some(sample) = samples.get(i) {
                env.play_ui_sound("tap.wav");
                *action = AppAction::OpenSample(env.assets.join(sample));
            }
        }
    }

    // -----------------------------------------------------------------
    // Guide tab
    // -----------------------------------------------------------------
    fn ui_guide(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        // Footer tab bar occupies the bottom 80 virtual pixels.
        let footer_top = 688.0;
        let content = gfx::vrect(0.0, 82.0, 1024.0, footer_top - 82.0);
        if let Some(p) = input.ptr {
            if input.scroll_y.abs() > 0.0 && gfx::hit(content, p) {
                self.guide_scroll =
                    (self.guide_scroll - input.scroll_y * 0.65).clamp(0.0, self.guide_max_scroll.max(0.0));
            }
        }
        let clip = gfx::clip_painter(painter, view, content);

        // Guide background.
        clip.rect_filled(content, 0.0, Color32::from_rgb(247, 246, 238));

        match self.guide_tab {
            GuideTab::About => {
                self.draw_guide_about(&clip, view, env);
                self.guide_max_scroll = self.guide_max_scroll.max(0.0);
            }
            GuideTab::Blocks => {
                self.draw_guide_blocks(&clip, view, env);
            }
            GuideTab::Interface => {
                self.draw_illustrated_guide(&clip, view, input, env, false);
                self.guide_max_scroll = 0.0;
                self.guide_scroll = 0.0;
            }
            GuideTab::Paint => {
                self.draw_illustrated_guide(&clip, view, input, env, true);
                self.guide_max_scroll = 0.0;
                self.guide_scroll = 0.0;
            }
        }

        // Footer background and borders.
        painter.rect_filled(
            view.rect(0.0, footer_top + 1.0, 1024.0, 768.0 - footer_top),
            0.0,
            Color32::from_rgb(232, 227, 202),
        );
        gfx::line(
            painter,
            view,
            pos2(0.0, footer_top + 1.0),
            pos2(1024.0, footer_top + 1.0),
            1.0,
            Color32::from_rgb(173, 172, 166),
        );
        let tabs = [
            (GuideTab::About, "ABOUT_SCRATCHJR", "assets/lobby/aboutOff.svg", "assets/lobby/aboutOn.svg"),
            (GuideTab::Interface, "INTERFACE_GUIDE", "assets/lobby/interfaceOff.svg", "assets/lobby/interfaceOn.svg"),
            (GuideTab::Paint, "PAINT_EDITOR_GUIDE", "assets/lobby/paintOff.svg", "assets/lobby/paintOn.svg"),
            (GuideTab::Blocks, "BLOCKS_GUIDE", "assets/lobby/blocksOff.svg", "assets/lobby/blocksOn.svg"),
        ];
        let mut switch_to: Option<GuideTab> = None;
        for (i, (tab, key, off, on)) in tabs.into_iter().enumerate() {
            let x = i as f32 * 256.0;
            let r = gfx::vrect(x, footer_top, 256.0, 80.0);
            let active = self.guide_tab == tab;
            if active {
                painter.rect_filled(
                    view.rect(x, footer_top + 1.0, 255.0, 79.0),
                    0.0,
                    Color32::from_rgba_unmultiplied(249, 248, 242, 150),
                );
            }
            if i > 0 {
                gfx::line(
                    painter,
                    view,
                    pos2(x, footer_top + 1.0),
                    pos2(x, 768.0),
                    1.0,
                    Color32::from_rgb(173, 172, 166),
                );
            }
            let icon = if active { on } else { off };
            let _ = env.draw_builtin(painter, view, icon, x + 8.0, footer_top + 8.0, 64.0, 64.0, Color32::WHITE);
            let label = self.t(key);
            gfx::text_family(
                painter,
                view,
                x + 78.0,
                footer_top + 34.0,
                Align2::LEFT_CENTER,
                &label,
                17.0,
                if active {
                    Color32::from_rgb(51, 51, 51)
                } else {
                    Color32::from_rgb(128, 128, 128)
                },
                false,
                "roboto",
            );
            if input.released {
                if let Some(p) = input.ptr {
                    if gfx::hit(r, p) && !active {
                        switch_to = Some(tab);
                    }
                }
            }
        }
        if let Some(tab) = switch_to {
            self.guide_tab = tab;
            self.guide_scroll = 0.0;
            self.guide_hotspot = 0;
            env.play_ui_sound("keydown.wav");
        }
    }

    fn draw_guide_about(&mut self, painter: &Painter, view: View, env: &mut UiEnv) {
        let x = 62.0;
        let max_w = 900.0;
        let mut y = 102.0 - self.guide_scroll;
        let title = self.t("ABOUT_SCRATCHJR");
        gfx::text_family(
            painter,
            view,
            x,
            y,
            Align2::LEFT_TOP,
            &title,
            40.7,
            Color32::from_rgb(245, 163, 34),
            true,
            "roboto",
        );
        y += 40.7 * 1.4 + 5.0;

        let sections: [(&str, &[&str]); 4] = [
            ("ABOUT_WHAT_IS", &["ABOUT_DESCRIPTION", "ABOUT_INSPIRED_BY"]),
            ("ABOUT_WHY_CREATE", &["ABOUT_WHY_CREATE_DESCRIPTION"]),
            ("ABOUT_WHO_CREATED", &["ABOUT_WHO_CREATED_DESCRIPTION"]),
            ("ABOUT_WHO_SUPPORTED", &["ABOUT_WHO_SUPPORTED_DESCRIPTION"]),
        ];
        let body_color = Color32::from_rgb(89, 89, 89);
        let head_color = Color32::from_rgb(40, 152, 205);
        for (head_key, paras) in sections {
            let head = self.t(head_key);
            gfx::text_family(
                painter,
                view,
                x,
                y,
                Align2::LEFT_TOP,
                &head,
                29.0,
                head_color,
                true,
                "roboto",
            );
            y += 29.0 * 2.0 + 10.0;
            for pk in paras {
                let body = self.t(pk);
                let h = self.draw_html_text(painter, view, x, y, &body, 21.9, body_color, max_w);
                y += h + 10.0;
            }
            y += 10.0;
        }
        // Literal list of backers from about.html.
        if let Ok(extra) = std::fs::read_to_string(env.assets.join("inapp/about_credits.txt")) {
            let body = decode_entities(extra.trim());
            let h = self.draw_html_text(painter, view, x, y, &body, 21.9, body_color, max_w);
            y += h + 10.0;
        }
        self.guide_max_scroll = (y + self.guide_scroll - 688.0 + 80.0).max(0.0);
    }

    fn draw_html_text(
        &self,
        painter: &Painter,
        view: View,
        x: f32,
        y: f32,
        raw: &str,
        size: f32,
        color: Color32,
        max_w: f32,
    ) -> f32 {
        // `<br/>` becomes newlines; other tags are stripped by strip_html.
        let text = strip_html(&raw.replace("<br/>", "\n").replace("<br>", "\n"));
        let (h, _) = gfx::text_wrapped_family(
            painter,
            view,
            x,
            y,
            Align2::LEFT_TOP,
            &text,
            size,
            color,
            false,
            max_w,
            1.0,
            "roboto",
        );
        h
    }

    fn draw_illustrated_guide(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        paint: bool,
    ) {
        let prefix = if paint { "PAINT_GUIDE_" } else { "INTERFACE_GUIDE_" };
        struct Spot {
            key: &'static str,
            #[allow(dead_code)]
            fx: f32,
            fy: f32,
        }
        let spots: Vec<Spot> = if paint {
            vec![
                Spot { key: "UNDO", fx: 0.09, fy: -0.12 },
                Spot { key: "REDO", fx: 0.19, fy: -0.12 },
                Spot { key: "SHAPE", fx: 0.30, fy: -0.12 },
                Spot { key: "CHARACTER_NAME", fx: 0.55, fy: -0.12 },
                Spot { key: "CUT", fx: 0.67, fy: -0.12 },
                Spot { key: "DUPLICATE", fx: 0.75, fy: -0.12 },
                Spot { key: "ROTATE", fx: 0.83, fy: -0.12 },
                Spot { key: "DRAG", fx: 0.91, fy: -0.12 },
                Spot { key: "SAVE", fx: 0.98, fy: -0.12 },
                Spot { key: "FILL", fx: 0.81, fy: 1.10 },
                Spot { key: "CAMERA", fx: 0.63, fy: 1.10 },
                Spot { key: "COLOR", fx: 0.40, fy: 1.10 },
                Spot { key: "LINE_WIDTH", fx: 0.16, fy: 1.10 },
            ]
        } else {
            vec![
                Spot { key: "SAVE", fx: 0.05, fy: -0.12 },
                Spot { key: "STAGE", fx: 0.15, fy: -0.12 },
                Spot { key: "PRESENTATION_MODE", fx: 0.25, fy: -0.12 },
                Spot { key: "GRID", fx: 0.34, fy: -0.12 },
                Spot { key: "CHANGE_BG", fx: 0.46, fy: -0.12 },
                Spot { key: "ADD_TEXT", fx: 0.55, fy: -0.12 },
                Spot { key: "RESET_CHAR", fx: 0.67, fy: -0.12 },
                Spot { key: "GREEN_FLAG", fx: 0.77, fy: -0.12 },
                Spot { key: "PAGES", fx: 0.87, fy: -0.12 },
                Spot { key: "UNDO_REDO", fx: 0.96, fy: -0.12 },
                Spot { key: "CHARACTERS", fx: 0.05, fy: 1.09 },
                Spot { key: "BLOCKS_CATEGORIES", fx: 0.20, fy: 1.09 },
                Spot { key: "BLOCKS_PALETTE", fx: 0.56, fy: 1.09 },
                Spot { key: "PROGRAMMING_AREA", fx: 0.72, fy: 1.09 },
                Spot { key: "PROGRAMMING_SCRIPT", fx: 0.88, fy: 1.09 },
            ]
        };
        if self.guide_hotspot >= spots.len() {
            self.guide_hotspot = 0;
        }

        let image_rel = if paint {
            "inapp/images/paint.png"
        } else {
            "inapp/images/interface.png"
        };
        let shot = gfx::vrect(92.0, 134.0, 440.0, 440.0 * 442.0 / 589.0);
        if let Some(tex) = env.tex.get_file(
            env.ctx,
            &format!("builtin:{image_rel}"),
            &env.assets.join(image_rel),
            2.0,
        ) {
            gfx::image_v(painter, view, tex, shot.min.x, shot.min.y, shot.width(), shot.height(), Color32::WHITE);
        }
        let _ = env.draw_builtin(
            painter,
            view,
            "inapp/images/keybackground.png",
            82.0,
            506.0,
            860.0,
            174.0,
            Color32::WHITE,
        );

        let top_count = spots.iter().filter(|sp| sp.fy < 0.0).count();
        let bottom_count = spots.len() - top_count;
        let mut selected: Option<usize> = None;
        let mut top_i = 0usize;
        let mut bottom_i = 0usize;
        for (i, sp) in spots.iter().enumerate() {
            let is_top = sp.fy < 0.0;
            let cx;
            let cy;
            let target_y;
            if is_top {
                let spacing = 80.0;
                cx = 512.0 + (top_i as f32 - (top_count as f32 - 1.0) / 2.0) * spacing;
                cy = 108.0;
                target_y = shot.min.y + 3.0;
                top_i += 1;
            } else {
                let spacing = if paint { 170.0 } else { 150.0 };
                cx = 512.0 + (bottom_i as f32 - (bottom_count as f32 - 1.0) / 2.0) * spacing;
                cy = 486.0;
                target_y = shot.max.y - 3.0;
                bottom_i += 1;
            }
            gfx::line(
                painter,
                view,
                pos2(cx, if is_top { cy + 20.0 } else { cy - 20.0 }),
                pos2(cx.clamp(shot.min.x + 10.0, shot.max.x - 10.0), target_y),
                1.0,
                Color32::from_rgb(150, 150, 150),
            );
            let r = gfx::vrect(cx - 20.2, cy - 20.2, 40.4, 40.4);
            let is_sel = self.guide_hotspot == i;
            let hot = input.ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
            let col = if is_sel {
                Color32::from_rgb(40, 152, 205)
            } else if hot {
                Color32::from_rgb(90, 90, 90)
            } else {
                Color32::from_rgb(128, 128, 128)
            };
            gfx::circle(
                painter,
                view,
                cx,
                cy,
                20.2,
                Color32::from_rgb(255, 255, 255),
                Some((1.2, col)),
            );
            gfx::text_family(
                painter,
                view,
                cx,
                cy + 1.0,
                Align2::CENTER_CENTER,
                &format!("{}", i + 1),
                17.7,
                if is_sel {
                    Color32::from_rgb(40, 152, 205)
                } else {
                    Color32::from_rgb(70, 70, 70)
                },
                false,
                "roboto",
            );
            if hot && input.released {
                selected = Some(i);
            }
        }
        if let Some(i) = selected {
            self.guide_hotspot = i;
            env.play_ui_sound("keydown.wav");
        }

        // Key header and description.
        let selected_key = spots[self.guide_hotspot].key;
        let raw_head = self
            .strings
            .get(&format!("{prefix}{selected_key}"))
            .cloned()
            .unwrap_or_else(|| selected_key.to_string());
        let mut head = strip_html(&raw_head);
        head = head
            .replace("{N, number}", &format!("{}", self.guide_hotspot + 1))
            .replace("{N,number}", &format!("{}", self.guide_hotspot + 1))
            .replace("{N}", &format!("{}", self.guide_hotspot + 1))
            .replace('|', "");
        let head = head.trim().to_string();
        gfx::text_family(
            painter,
            view,
            98.0,
            520.0,
            Align2::LEFT_TOP,
            &head,
            23.0,
            Color32::from_rgb(40, 152, 205),
            true,
            "roboto",
        );
        let desc = self.t(&format!("{prefix}{selected_key}_DESCRIPTION"));
        gfx::text_wrapped_family(
            painter,
            view,
            108.0,
            550.0,
            Align2::LEFT_TOP,
            &desc,
            17.7,
            Color32::from_rgb(128, 128, 128),
            false,
            810.0,
            2.0,
            "roboto",
        );
    }

    fn draw_guide_blocks(&mut self, painter: &Painter, view: View, env: &mut UiEnv) {
        struct Cat {
            head: &'static str,
            color: Color32,
            rows: &'static [&'static [(&'static str, &'static str)]],
        }
        let cats: [Cat; 6] = [
            Cat {
                head: "BLOCKS_TRIGGERING_BLOCKS",
                color: Color32::from_rgb(244, 224, 37),
                rows: &[
                    &[("BLOCKS_GREEN_FLAG", "onflag.png"), ("BLOCKS_ON_TAP", "ontap.png")],
                    &[("BLOCKS_SEND_MESSAGE", "messagesend.png"), ("BLOCKS_ON_MESSAGE", "messagereceive.png")],
                    &[("BLOCKS_ON_TOUCH", "onbump.png")],
                ],
            },
            Cat {
                head: "BLOCKS_MOTION_BLOCKS",
                color: Color32::from_rgb(74, 140, 227),
                rows: &[
                    &[("BLOCKS_MOVE_RIGHT", "right.png"), ("BLOCKS_MOVE_LEFT", "left.png")],
                    &[("BLOCKS_MOVE_UP", "up.png"), ("BLOCKS_MOVE_DOWN", "down.png")],
                    &[("BLOCKS_TURN_RIGHT", "turnright.png"), ("BLOCKS_TURN_LEFT", "turnleft.png")],
                    &[("BLOCKS_HOP", "hop.png"), ("BLOCKS_GO_HOME", "gohome.png")],
                ],
            },
            Cat {
                head: "BLOCKS_LOOKS_BLOCKS",
                color: Color32::from_rgb(205, 124, 209),
                rows: &[
                    &[("BLOCKS_SAY", "say.png"), ("BLOCKS_GROW", "grow.png")],
                    &[("BLOCKS_SHRINK", "shrink.png"), ("BLOCKS_RESET_SIZE", "reset.png")],
                    &[("BLOCKS_HIDE", "hide.png"), ("BLOCKS_SHOW", "show.png")],
                ],
            },
            Cat {
                head: "BLOCKS_SOUND_BLOCKS",
                color: Color32::from_rgb(72, 204, 126),
                rows: &[&[("BLOCKS_POP", "pop.png"), ("BLOCKS_PLAY_RECORDED", "playsound.png")]],
            },
            Cat {
                head: "BLOCKS_CONTROL_BLOCKS",
                color: Color32::from_rgb(255, 178, 84),
                rows: &[
                    &[("BLOCKS_WAIT", "wait.png"), ("BLOCKS_STOP", "stop.png")],
                    &[("BLOCKS_SET_SPEED", "speed.png"), ("BLOCKS_REPEAT", "repeat.png")],
                ],
            },
            Cat {
                head: "BLOCKS_END_BLOCKS",
                color: Color32::from_rgb(234, 36, 36),
                rows: &[
                    &[("BLOCKS_END", "end.png"), ("BLOCKS_REPEAT_FOREVER", "forever.png")],
                    &[("BLOCKS_GO_TO_PAGE", "page.png")],
                ],
            },
        ];
        let mut y = 106.0 - self.guide_scroll;
        let margin = 122.5;
        let col_w = 372.0;
        let desc_w = 265.3;
        for cat in cats {
            y += 75.8;
            painter.rect_filled(view.rect(margin, y, 354.7, 47.0), 0.0, cat.color);
            let head = self.t(cat.head).to_uppercase();
            gfx::text_family(
                painter,
                view,
                margin + 19.0,
                y + 23.5,
                Align2::LEFT_CENTER,
                &head,
                21.1,
                Color32::WHITE,
                true,
                "roboto",
            );
            y += 47.0;
            painter.rect_filled(
                view.rect(margin, y, 1024.0 - margin * 2.0, 2.5),
                0.0,
                cat.color,
            );
            y += 2.5;
            for row in cat.rows {
                let mut col_heights = [0.0f32; 2];
                for (ci, (key, img)) in row.iter().enumerate() {
                    let cx = margin + 20.0 + ci as f32 * col_w;
                    let top = y + 20.0;
                    let title = self.t(key);
                    gfx::text_family(
                        painter,
                        view,
                        cx,
                        top,
                        Align2::LEFT_TOP,
                        &title,
                        19.2,
                        Color32::from_rgb(70, 70, 70),
                        false,
                        "roboto",
                    );
                    let title_h = 19.2 * 1.3;
                    gfx::line(
                        painter,
                        view,
                        pos2(cx, top + title_h + 6.0),
                        pos2(cx + col_w - 40.0, top + title_h + 6.0),
                        1.0,
                        Color32::from_rgb(191, 191, 191),
                    );
                    let img_y = top + title_h + 6.0 + 25.3;
                    let _ = env.draw_builtin(
                        painter,
                        view,
                        &format!("inapp/images/{img}"),
                        cx + 12.6,
                        img_y,
                        94.8,
                        56.0,
                        Color32::WHITE,
                    );
                    let desc_y = img_y + 56.0 + 25.3;
                    let desc = self.t(&format!("{key}_DESCRIPTION"));
                    let (h, _) = gfx::text_wrapped_family(
                        painter,
                        view,
                        cx,
                        desc_y,
                        Align2::LEFT_TOP,
                        &desc,
                        17.66,
                        Color32::from_rgb(111, 111, 110),
                        false,
                        desc_w,
                        10.2,
                        "roboto",
                    );
                    col_heights[ci] = (desc_y + h - top).max(0.0);
                }
                let row_h = col_heights[0].max(col_heights[1]) + 20.0;
                y += row_h;
            }
        }
        y += 100.0;
        self.guide_max_scroll = (y + self.guide_scroll - 688.0 + 60.0).max(0.0);
    }

    // -----------------------------------------------------------------
    // Settings tab (language selector)
    // -----------------------------------------------------------------
    fn ui_settings(&mut self, painter: &Painter, view: View, input: &FrameInput, env: &mut UiEnv) {
        let content_left = 62.0;
        // Top-half subtle white sheen used by the official settings page.
        painter.rect_filled(
            view.rect(0.0, 82.0, 1024.0, 340.0),
            0.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 40),
        );
        let title = self.t("SELECT_LANGUAGE");
        gfx::text_family(
            painter,
            view,
            512.0,
            158.0,
            Align2::CENTER_CENTER,
            &title,
            34.6,
            Color32::from_rgb(245, 163, 34),
            true,
            "roboto",
        );
        let btn_w = 235.52;
        let btn_h = 62.67;
        let gap_x = 30.72;
        let gap_y = 20.48;
        let start_x = content_left + gap_x;
        let start_y = 228.0;
        let mut chosen: Option<(&str, &str)> = None;
        for (i, (label, code)) in LOCALES.iter().enumerate() {
            let col = i % 3;
            let row = i / 3;
            let r = gfx::vrect(
                start_x + col as f32 * (btn_w + gap_x),
                start_y + row as f32 * (btn_h + gap_y),
                btn_w,
                btn_h,
            );
            let selected = self.language == *code;
            let hot = input.ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
            let fill = if selected {
                HOME
            } else if hot {
                Color32::from_rgb(70, 180, 230)
            } else {
                BLUE
            };
            gfx::rounded_rect(painter, view, r.min.x, r.min.y, r.width(), r.height(), 15.0, fill, None);
            // Top-half linear white sheen (rgba(255,255,255,0.2)).
            painter.rect_filled(
                view.rect(r.min.x, r.min.y, r.width(), r.height() * 0.5),
                0.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 34),
            );
            gfx::text_family(
                painter,
                view,
                r.center().x,
                r.center().y,
                Align2::CENTER_CENTER,
                label,
                34.5,
                Color32::WHITE,
                false,
                "roboto",
            );
            if selected {
                let _ = env.draw_builtin(
                    painter,
                    view,
                    "assets/ui/languageConfirm.svg",
                    r.max.x - 22.5,
                    r.min.y - 22.5,
                    45.0,
                    45.0,
                    Color32::WHITE,
                );
            }
            if hot && input.released {
                chosen = Some((label, code));
            }
        }
        if let Some((_, code)) = chosen {
            env.play_ui_sound("tap.wav");
            if self.language != code {
                self.language = code.to_string();
                self.load_locale(env.assets);
                self.save_prefs(env.store);
            }
        }
    }

    // -----------------------------------------------------------------
    // Chrome: background, top bar tabs and contextual title band
    // -----------------------------------------------------------------
    fn draw_chrome(&self, painter: &Painter, view: View, env: &mut UiEnv) {
        // Official frame: #E8E3CA with a 70% white wash down to 90% height.
        painter.rect_filled(view.canvas_rect(), 0.0, CREAM);
        painter.rect_filled(
            view.rect(0.0, 0.0, 1024.0, 768.0 * 0.9),
            0.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 178),
        );
        painter.rect_filled(
            view.rect(0.0, 768.0 * 0.9, 1024.0, 768.0 * 0.1),
            0.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 40),
        );

        // Top bar: 80px with a white-to-transparent vertical gradient.
        painter.rect_filled(
            view.rect(0.0, 0.0, 1024.0, 80.0),
            0.0,
            Color32::from_rgb(232, 227, 202),
        );
        painter.rect_filled(
            view.rect(0.0, 0.0, 1024.0, 26.0),
            0.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 170),
        );
        gfx::line(painter, view, pos2(0.0, 80.0), pos2(1024.0, 80.0), 1.0, Color32::from_rgb(173, 172, 166));
        gfx::line(painter, view, pos2(0.0, 81.0), pos2(1024.0, 81.0), 1.0, Color32::WHITE);

        let active = self.tab;
        // Active tab plates extend to y=83 (10.81vh).
        if active == LobbyTab::Home {
            gfx::rect(painter, view, 246.0, 1.0, 123.0, 82.0, HOME, None);
        } else if active == LobbyTab::Samples {
            gfx::rect(painter, view, 369.0, 1.0, 123.0, 82.0, HELP_BLUE, None);
        } else if active == LobbyTab::Settings {
            gfx::rect(
                painter,
                view,
                782.0,
                1.0,
                123.0,
                82.0,
                Color32::from_rgb(232, 227, 202),
                None,
            );
            gfx::rect(
                painter,
                view,
                782.0,
                1.0,
                123.0,
                42.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 100),
                None,
            );
        } else {
            gfx::rect(
                painter,
                view,
                906.0,
                1.0,
                123.0,
                82.0,
                Color32::from_rgb(232, 227, 202),
                None,
            );
            gfx::rect(
                painter,
                view,
                906.0,
                1.0,
                123.0,
                42.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 100),
                None,
            );
        }

        // Dark borders and inserted white rules between the top-bar cells.
        for x in [245.8f32, 369.0, 781.5, 905.5, 1028.0] {
            gfx::line(
                painter,
                view,
                pos2(x, 0.0),
                pos2(x, 83.0),
                1.0,
                Color32::from_rgb(173, 172, 166),
            );
        }
        for x in [243.3f32, 491.0, 492.0, 783.0, 908.0] {
            gfx::line(
                painter,
                view,
                pos2(x, 2.0),
                pos2(x, 80.0),
                1.0,
                Color32::WHITE,
            );
        }

        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/scratchJrlogo.svg",
            13.0,
            2.0,
            220.0,
            77.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/house.svg",
            259.0,
            2.0,
            97.0,
            77.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/help.svg",
            383.0,
            2.0,
            97.0,
            77.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            if active == LobbyTab::Settings {
                "assets/lobby/gearOn.svg"
            } else {
                "assets/lobby/gearOff.svg"
            },
            795.0,
            2.0,
            97.0,
            77.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            if active == LobbyTab::Guide {
                "assets/lobby/bookOn.svg"
            } else {
                "assets/lobby/bookOff.svg"
            },
            919.0,
            2.0,
            97.0,
            77.0,
            Color32::WHITE,
        );

        // Contextual header bands (Home orange, Samples two blue bands).
        let draw_band_label = |y: f32, label: &str, shadow: Color32| {
            gfx::text_family(
                painter,
                view,
                20.5,
                y + 24.5,
                Align2::LEFT_CENTER,
                label,
                26.9,
                shadow,
                true,
                "roboto",
            );
            gfx::text_family(
                painter,
                view,
                20.5,
                y + 22.5,
                Align2::LEFT_CENTER,
                label,
                26.9,
                Color32::WHITE,
                true,
                "roboto",
            );
        };
        match self.tab {
            LobbyTab::Home => {
                gfx::rect(painter, view, 0.0, 83.0, 1024.0, 45.0, HOME, None);
                let label = self.t("MY_PROJECTS");
                draw_band_label(83.0, &label, HOME_SHADOW);
                gfx::line(
                    painter,
                    view,
                    pos2(0.0, 128.0),
                    pos2(1024.0, 128.0),
                    1.0,
                    Color32::from_rgb(173, 172, 166),
                );
            }
            LobbyTab::Samples => {
                gfx::rect(painter, view, 0.0, 83.0, 1024.0, 45.0, HELP_BLUE, None);
                let quick = self.t("QUICK_INTRO");
                draw_band_label(83.0, &quick, HELP_SHADOW);
                gfx::line(
                    painter,
                    view,
                    pos2(0.0, 128.0),
                    pos2(1024.0, 128.0),
                    1.0,
                    Color32::from_rgb(173, 172, 166),
                );
                gfx::rect(painter, view, 0.0, 128.0, 1024.0, 45.0, HELP_BLUE, None);
                let samples = self.t("SAMPLE_PROJECTS");
                draw_band_label(128.0, &samples, HELP_SHADOW);
                gfx::line(
                    painter,
                    view,
                    pos2(0.0, 129.0),
                    pos2(1024.0, 129.0),
                    1.0,
                    Color32::WHITE,
                );
                gfx::line(
                    painter,
                    view,
                    pos2(0.0, 173.0),
                    pos2(1024.0, 173.0),
                    1.0,
                    Color32::from_rgb(173, 172, 166),
                );
            }
            LobbyTab::Guide | LobbyTab::Settings => {}
        }
    }

    fn draw_new_tile(&self, painter: &Painter, view: View, env: &mut UiEnv, tile: Rect) {
        let frame = Self::frame_rect(tile);
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lobby/newproject.png",
            frame.min.x,
            frame.min.y,
            frame.width(),
            frame.height(),
            Color32::WHITE,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_project_tile(
        &self,
        painter: &Painter,
        view: View,
        env: &mut UiEnv,
        proj: &StoredProject,
        tile: Rect,
        show_delete: bool,
    ) {
        let frame = Self::frame_rect(tile);
        let art = match proj.page_count.clamp(1, 4) {
            1 => "assets/lobby/project1.png",
            2 => "assets/lobby/project2.png",
            3 => "assets/lobby/project3.png",
            _ => "assets/lobby/project4.png",
        };
        let _ = env.draw_builtin(
            painter,
            view,
            art,
            frame.min.x,
            frame.min.y,
            frame.width(),
            frame.height(),
            Color32::WHITE,
        );

        let pr = Self::preview_rect(tile);
        let clipped = gfx::clip_painter(painter, view, pr);
        clipped.rect_filled(view.vr(pr), 0.0, Color32::from_rgb(190, 233, 246));
        if let Some(project) = self.previews.get(&proj.id) {
            let thumb_shown = project
                .meta
                .thumbnail
                .as_ref()
                .and_then(|t| t.md5.as_deref())
                .map(|md5| {
                    env.draw_project_asset(
                        &clipped,
                        view,
                        &proj.id,
                        "thumbnails",
                        md5,
                        pr.min.x,
                        pr.min.y,
                        pr.width(),
                        pr.height(),
                        Color32::WHITE,
                    )
                })
                .unwrap_or(false);
            if !thumb_shown {
                draw_mini_project(&clipped, view, env, &proj.id, project, pr);
            }
        } else {
            gfx::text(
                &clipped,
                view,
                pr.center().x,
                pr.center().y,
                Align2::CENTER_CENTER,
                "Project",
                14.0,
                Color32::from_rgb(110, 130, 140),
                false,
            );
        }

        // Title: width 192 at tile.x, bold 13px #355E7C, centered at y+172.5.
        let title = ellipsize(env.ctx, view, &proj.name, 13.0, true, "roboto", 192.0);
        gfx::text_family(
            painter,
            view,
            tile.min.x + 96.0,
            tile.min.y + 172.5,
            Align2::CENTER_CENTER,
            &title,
            13.0,
            INK,
            true,
            "roboto",
        );

        if show_delete {
            let dr = Self::delete_badge_rect(tile);
            let _ = env.draw_builtin(
                painter,
                view,
                "assets/ui/closeit.svg",
                dr.min.x,
                dr.min.y,
                dr.width(),
                dr.height(),
                Color32::WHITE,
            );
        }
    }
}

fn decode_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&aacute;", "á")
        .replace("&Aacute;", "Á")
        .replace("&acirc;", "â")
        .replace("&agrave;", "à")
        .replace("&auml;", "ä")
        .replace("&auml", "ä")
        .replace("&ccedil;", "ç")
        .replace("&eacute;", "é")
        .replace("&Eacute;", "É")
        .replace("&egrave;", "è")
        .replace("&ecirc;", "ê")
        .replace("&iacute;", "í")
        .replace("&Iacute;", "Í")
        .replace("&oacute;", "ó")
        .replace("&Oacute;", "Ó")
        .replace("&ouml;", "ö")
        .replace("&Ouml;", "Ö")
        .replace("&uacute;", "ú")
        .replace("&Uacute;", "Ú")
        .replace("&uuml;", "ü")
        .replace("&Uuml;", "Ü")
        .replace("&ntilde;", "ñ")
        .replace("&Ntilde;", "Ñ")
        .replace("&scaron;", "š")
        .replace("&yacute;", "ý")
        .replace("&zccaron;", "ž")
        .replace("&zcaron;", "ž")
        .replace("&Oslash;", "Ø")
        .replace("&oslash;", "ø")
        .replace("&middot;", "·")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&hellip;", "…")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&aacute", "á")
        .replace("&nacute;", "ń")
}

/// Convert the tiny HTML snippets used by the original guide strings into
/// plain wrapped text (block tags become spaces, entities decoded).
fn strip_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_entities(&out)
}

/// Truncate single-line text with an ellipsis so it fits `max_w`.
fn ellipsize(
    ctx: &eframe::egui::Context,
    view: View,
    text: &str,
    size: f32,
    bold: bool,
    family: &str,
    max_w: f32,
) -> String {
    if gfx::measure_family(ctx, view, text, size, bold, family).x <= max_w {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let mut candidate: String = chars.iter().collect();
        candidate.push('…');
        if gfx::measure_family(ctx, view, &candidate, size, bold, family).x <= max_w {
            return candidate;
        }
    }
    "…".to_string()
}

/// Draw the first page of a project scaled into `rect` (mini project preview).
pub fn draw_mini_project(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    project_id: &str,
    project: &Project,
    rect: Rect,
) {
    let Some(page) = project.data.pages.first() else {
        return;
    };
    let sx = rect.width() / 480.0;
    let sy = rect.height() / 360.0;
    if let Some(bg) = &page.background {
        let _ = env.draw_project_asset(
            painter,
            view,
            project_id,
            "backgrounds",
            bg,
            rect.min.x,
            rect.min.y,
            rect.width(),
            rect.height(),
            Color32::WHITE,
        );
    } else {
        gfx::rect(
            painter,
            view,
            rect.min.x,
            rect.min.y,
            rect.width(),
            rect.height(),
            Color32::from_rgb(191, 233, 245),
            None,
        );
    }
    for spr in &page.sprites {
        if spr.is_text() || !spr.shown || spr.opacity < 0.05 {
            continue;
        }
        let Some(md5) = &spr.md5 else {
            continue;
        };
        let w = spr.w * spr.scale * sx;
        let h = spr.h * spr.scale * sy;
        let x = rect.min.x + spr.x * sx - w / 2.0;
        let y = rect.min.y + spr.y * sy - h / 2.0;
        let _ = env.draw_project_asset(
            painter,
            view,
            project_id,
            "characters",
            md5,
            x,
            y,
            w,
            h,
            Color32::from_white_alpha((spr.opacity * 255.0) as u8),
        );
    }
}
