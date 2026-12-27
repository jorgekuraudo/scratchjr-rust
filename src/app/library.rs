//! Character and background library, styled after the original full-screen
//! `libframe` (pagebkg top bar, centred blue title, brush/OK/cancel actions,
//! patterned background, and `thumbOn`/`thumbOff` asset boxes).

use super::gfx::{self, Align2, View};
use super::{FrameInput, UiEnv};
use crate::assets::MediaItem;
use crate::model::{Project, SpriteType, STAGE_HEIGHT, STAGE_WIDTH};
use eframe::egui::{self, Color32, Key, Painter, Pos2, Rect};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryKind {
    Character,
    Background,
}

#[derive(Clone, Debug)]
pub enum LibraryAction {
    None,
    Close,
    AddCharacter(MediaItem),
    AddBackground(MediaItem),
    PaintBackground(Option<MediaItem>),
    PaintCharacter(Option<MediaItem>),
}

#[derive(Clone, Debug)]
pub struct LibraryModal {
    pub kind: LibraryKind,
    pub scroll: f32,
    pub selected: Option<String>,
    project_id: Option<String>,
    custom: Vec<MediaItem>,
    scroll_drag: Option<(f32, f32)>,
    bar_consumed_click: bool,
    removed: HashSet<String>,
    hold: Option<(String, Pos2, std::time::Instant)>,
    shake: Option<String>,
}

impl LibraryModal {
    pub fn new(kind: LibraryKind) -> Self {
        Self {
            kind,
            scroll: 0.0,
            selected: None,
            project_id: None,
            custom: Vec::new(),
            scroll_drag: None,
            bar_consumed_click: false,
            removed: HashSet::new(),
            hold: None,
            shake: None,
        }
    }

    /// Include the project's own painted characters/backgrounds ahead of the
    /// bundled catalogue, matching the original `usershapes`/`userbkgs` rows.
    pub fn with_project(mut self, project_id: &str, project: &Project) -> Self {
        self.project_id = Some(project_id.to_string());
        let mut seen = HashSet::new();
        match self.kind {
            LibraryKind::Character => {
                for page in &project.data.pages {
                    for spr in &page.sprites {
                        if spr.kind != SpriteType::Sprite {
                            continue;
                        }
                        // Painted assets are stored as custom_<timestamp>.png.
                        if let Some(md5) = &spr.md5 {
                            if md5.starts_with("custom_") && seen.insert(md5.clone()) {
                                self.custom.push(MediaItem {
                                    md5: md5.clone(),
                                    width: spr.w,
                                    height: spr.h,
                                    ext: "png".into(),
                                    name: spr.name.clone(),
                                    order: "0,custom".into(),
                                    tags: Vec::new(),
                                });
                            }
                        }
                    }
                }
            }
            LibraryKind::Background => {
                for page in &project.data.pages {
                    if let Some(bg) = &page.background {
                        if bg.starts_with("custom_") && seen.insert(bg.clone()) {
                            self.custom.push(MediaItem {
                                md5: bg.clone(),
                                width: STAGE_WIDTH,
                                height: STAGE_HEIGHT,
                                ext: "png".into(),
                                name: "My Background".into(),
                                order: "0,custom".into(),
                                tags: Vec::new(),
                            });
                        }
                    }
                }
            }
        }
        self
    }

    fn scrollbar_thumb_h(&self, view_h: f32, content_h: f32) -> f32 {
        (view_h / content_h * (view_h - 16.0)).max(44.0)
    }

    fn paint_rect() -> Rect {
        gfx::vrect(785.0, 5.0, 65.0, 65.0)
    }

    fn ok_rect() -> Rect {
        gfx::vrect(870.0, 5.0, 65.0, 65.0)
    }

    fn cancel_rect() -> Rect {
        gfx::vrect(949.0, 5.0, 65.0, 65.0)
    }

    /// Scroll viewport matching `Library.resizeScroll()`: width `1024 - 20`
    /// (leaving room for the scrollbar) below the 75px top bar with the
    /// original `11.72vh` (~90px) top padding already applied by the grid
    /// origin, and height `768 - 120`.
    fn grid_rect() -> Rect {
        gfx::vrect(0.0, 90.0, 1004.0, 648.0)
    }

    pub fn items(&self, env: &UiEnv) -> Vec<MediaItem> {
        let bundled = match self.kind {
            LibraryKind::Character => env.media.sprites.clone(),
            LibraryKind::Background => env.media.backgrounds.clone(),
        };
        let mut out: Vec<MediaItem> = self
            .custom
            .iter()
            .filter(|it| !self.removed.contains(&it.md5))
            .cloned()
            .collect();
        out.extend(bundled);
        out
    }

    fn action_for(&self, item: &MediaItem) -> LibraryAction {
        match self.kind {
            LibraryKind::Character => LibraryAction::AddCharacter(item.clone()),
            LibraryKind::Background => LibraryAction::AddBackground(item.clone()),
        }
    }

    pub fn ui(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) -> LibraryAction {
        if input.key_pressed(Key::Escape) {
            return LibraryAction::Close;
        }

        // Full-screen patterned background (`libbkg.png`, background-size 100%,
        // single unscaled 1024 x 768 draw — no seam/slicing).
        if !env.draw_builtin(
            painter,
            view,
            "assets/libbkg.png",
            0.0,
            0.0,
            1024.0,
            768.0,
            Color32::WHITE,
        ) {
            painter.rect_filled(view.canvas_rect(), 0.0, Color32::from_rgb(236, 231, 214));
        }

        // Top bar (`pagebkg.png`, 9.77vh = 75px).
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/pagebkg.png",
            0.0,
            0.0,
            1024.0,
            75.0,
            Color32::WHITE,
        );
        gfx::rect(
            painter,
            view,
            0.0,
            75.0,
            1024.0,
            2.0,
            Color32::from_rgba_unmultiplied(166, 168, 171, 160),
            None,
        );

        // Official asset list starts with a `none` blank card, then custom
        // user assets, an <hr class="bigdivide"> separator, then bundled art.
        let bundled: Vec<MediaItem> = match self.kind {
            LibraryKind::Character => env.media.sprites.clone(),
            LibraryKind::Background => env.media.backgrounds.clone(),
        };
        let custom: Vec<MediaItem> = self
            .custom
            .iter()
            .filter(|it| !self.removed.contains(&it.md5))
            .cloned()
            .collect();
        let mut items: Vec<MediaItem> = Vec::with_capacity(1 + custom.len() + bundled.len());
        let none_name = match self.kind {
            LibraryKind::Character => "Character",
            LibraryKind::Background => "Background",
        };
        items.push(MediaItem {
            md5: "none".into(),
            width: STAGE_WIDTH,
            height: STAGE_HEIGHT,
            ext: "none".into(),
            name: none_name.into(),
            order: String::new(),
            tags: Vec::new(),
        });
        items.extend(custom.iter().cloned());
        let split_at = items.len();
        items.extend(bundled);

        let selected_item = self
            .selected
            .as_ref()
            .and_then(|md5| items.iter().find(|it| &it.md5 == md5))
            .cloned();
        let selected_name = selected_item.as_ref().map(|it| it.name.clone());
        let title = selected_name.unwrap_or_else(|| match self.kind {
            LibraryKind::Character => "Choose a Character".into(),
            LibraryKind::Background => "Choose a Background".into(),
        });
        // `.assetname p`: centred 32px medium #4682B5 with a dark engraved shadow.
        gfx::text(
            painter,
            view,
            512.0,
            25.0,
            Align2::CENTER_CENTER,
            &title,
            31.0,
            Color32::from_rgb(13, 29, 40),
            true,
        );
        gfx::text(
            painter,
            view,
            512.0,
            24.0,
            Align2::CENTER_CENTER,
            &title,
            31.0,
            Color32::from_rgb(70, 130, 181),
            true,
        );

        let ptr = input.ptr;
        // Paint is enabled only for editable native SVG assets and the blank
        // `none` card; otherwise the icon has opacity 0 and is inert.
        let paintable = match &selected_item {
            None => false,
            Some(it) => {
                it.md5 == "none"
                    || it.ext.eq_ignore_ascii_case("svg")
                    || it.md5.starts_with("custom_")
            }
        };
        if paintable {
            let r = Self::paint_rect();
            let hovered = ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
            let asset = if hovered && input.down {
                "assets/paint/paintbrushPressed.svg"
            } else {
                "assets/paint/paintbrush.svg"
            };
            let _ = env.draw_builtin(
                painter,
                view,
                asset,
                r.min.x,
                r.min.y,
                r.width(),
                r.height(),
                Color32::WHITE,
            );
        }
        // OK and Cancel action buttons.
        let ok_r = Self::ok_rect();
        let cancel_r = Self::cancel_rect();
        let ok_down = input.down && ptr.map(|p| gfx::hit(ok_r, p)).unwrap_or(false);
        let cancel_down = input.down && ptr.map(|p| gfx::hit(cancel_r, p)).unwrap_or(false);
        let _ = env.draw_builtin(
            painter,
            view,
            if ok_down {
                "assets/paint/okPressed.svg"
            } else {
                "assets/paint/ok.svg"
            },
            ok_r.min.x,
            ok_r.min.y,
            ok_r.width(),
            ok_r.height(),
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            if cancel_down {
                "assets/paint/cancelPressed.svg"
            } else {
                "assets/paint/cancel.svg"
            },
            cancel_r.min.x,
            cancel_r.min.y,
            cancel_r.width(),
            cancel_r.height(),
            Color32::WHITE,
        );

        // Asset grid: 5 columns of 188px cells (140px `assetbox` + 12px
        // margins/padding) inside `.innerlibrary` below the top bar.
        let grid = Self::grid_rect();
        let grid_painter = gfx::clip_painter(painter, view, grid);
        let cols = 5usize;
        let cell_w = 188.0;
        let cell_h = 188.0;
        let grid_origin_x = grid.min.x + ((grid.width() - cols as f32 * cell_w) * 0.5).floor();
        let compute_layout = |scroll: f32| -> (Vec<(usize, Rect)>, Option<f32>, f32) {
            let mut placements = Vec::new();
            let mut divider_y = None;
            let mut y = grid.min.y + 12.0 - scroll;
            let mut col = 0usize;
            for i in 0..items.len() {
                if i == split_at {
                    if col > 0 {
                        y += cell_h;
                        col = 0;
                    }
                    divider_y = Some(y + 6.0);
                    y += 18.0;
                }
                let x = grid_origin_x + col as f32 * cell_w + 12.0;
                placements.push((i, gfx::vrect(x, y, 164.0, 164.0)));
                col += 1;
                if col == cols {
                    col = 0;
                    y += cell_h;
                }
            }
            if col > 0 {
                y += cell_h;
            }
            (placements, divider_y, y - (grid.min.y + 12.0 - scroll))
        };
        let (_, _, content_h) = compute_layout(0.0);
        let max_scroll = (content_h + 32.0 - grid.height()).max(0.0);
        let track_x = grid.max.x - 8.0;
        let track_y = grid.min.y + 8.0;
        let track_h = grid.height() - 16.0;
        let scrollbar_hit = Rect::from_min_max(
            egui::pos2(track_x - 10.0, track_y),
            egui::pos2(track_x + 14.0, track_y + track_h),
        );
        if let Some(p) = ptr {
            if input.pressed && max_scroll > 0.0 && gfx::hit(scrollbar_hit, p) {
                self.scroll_drag = Some((p.y, self.scroll));
            }
            if input.scroll_y.abs() > 0.0 && hit_with_margin(grid, p, 12.0) {
                self.scroll = (self.scroll - input.scroll_y * 0.45).clamp(0.0, max_scroll);
            }
            if let Some((start_y, start_scroll)) = self.scroll_drag {
                if input.down {
                    let travel =
                        (track_h - self.scrollbar_thumb_h(grid.height(), content_h)).max(1.0);
                    self.scroll = (start_scroll + (p.y - start_y) / travel * max_scroll)
                        .clamp(0.0, max_scroll);
                }
            }
        }
        if !input.down && self.scroll_drag.take().is_some() {
            self.bar_consumed_click = true;
        }
        let scrollbar_active = self.scroll_drag.is_some();
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        let (placements, divider_y, _) = compute_layout(self.scroll);

        // Thin draggable scrollbar.
        if max_scroll > 0.0 {
            gfx::rounded_rect(
                &grid_painter,
                view,
                track_x,
                track_y,
                6.0,
                track_h,
                3.0,
                Color32::from_rgba_unmultiplied(120, 120, 120, 50),
                None,
            );
            let thumb_h = self.scrollbar_thumb_h(grid.height(), content_h);
            let thumb_y = track_y + (self.scroll / max_scroll) * (track_h - thumb_h);
            gfx::rounded_rect(
                &grid_painter,
                view,
                track_x,
                thumb_y,
                6.0,
                thumb_h,
                3.0,
                if scrollbar_active {
                    Color32::from_rgb(105, 105, 105)
                } else {
                    Color32::from_rgb(150, 150, 150)
                },
                None,
            );
        }
        if let Some(dy) = divider_y {
            if dy > grid.min.y - 10.0 && dy < grid.max.y + 10.0 {
                gfx::rect(
                    &grid_painter,
                    view,
                    12.0,
                    dy,
                    1000.0,
                    4.0,
                    Color32::from_rgba_unmultiplied(166, 168, 171, 95),
                    None,
                );
            }
        }

        let mut hovered_item: Option<usize> = None;
        let mut hovered_rect: Option<Rect> = None;
        let mut shake_rect: Option<Rect> = None;
        for (i, hit_box) in &placements {
            let i = *i;
            let hit_box = *hit_box;
            let item = &items[i];
            if hit_box.max.y < grid.min.y - 10.0 || hit_box.min.y > grid.max.y + 10.0 {
                if self.shake.as_deref() == Some(item.md5.as_str()) {
                    shake_rect = Some(hit_box);
                }
                continue;
            }
            let frame_h = 164.0 * 111.0 / 137.0;
            let frame_r = gfx::vrect(hit_box.min.x, hit_box.min.y, 164.0, frame_h);
            let hovered = ptr
                .map(|p| gfx::hit(hit_box, p) && grid.contains(p))
                .unwrap_or(false);
            if hovered {
                hovered_item = Some(i);
                hovered_rect = Some(hit_box);
            }
            if self.shake.as_deref() == Some(item.md5.as_str()) {
                shake_rect = Some(hit_box);
            }
            let selected = self.selected.as_deref() == Some(item.md5.as_str());
            let frame = if selected {
                "assets/paint/thumbOn.png"
            } else {
                "assets/paint/thumbOff.png"
            };
            let _ = env.draw_builtin(
                &grid_painter,
                view,
                frame,
                frame_r.min.x,
                frame_r.min.y,
                frame_r.width(),
                frame_r.height(),
                Color32::WHITE,
            );

            let thumb_box = Rect::from_center_size(frame_r.center(), egui::vec2(120.0, 90.0));
            if item.md5 == "none" {
                // Blank card uses ScratchJr.stagecolor #F5F2F7.
                gfx::rect(
                    &grid_painter,
                    view,
                    thumb_box.min.x,
                    thumb_box.min.y,
                    thumb_box.width(),
                    thumb_box.height(),
                    Color32::from_rgb(245, 242, 247),
                    None,
                );
            } else {
                let custom_path = self.project_id.as_deref().and_then(|pid| {
                    let category = match self.kind {
                        LibraryKind::Character => "characters",
                        LibraryKind::Background => "backgrounds",
                    };
                    env.store.project_media_path(pid, category, &item.md5)
                });
                let path = custom_path.or_else(|| {
                    if item.md5.starts_with("custom_") {
                        env.store.library_asset_path(&item.md5)
                    } else {
                        let stem = item.md5.rsplit_once('.').map(|x| x.0).unwrap_or(&item.md5);
                        let png = env
                            .store
                            .assets_root()
                            .join("pnglibrary")
                            .join(format!("{stem}.png"));
                        png.is_file()
                            .then_some(png)
                            .or_else(|| env.store.library_asset_path(&item.md5))
                    }
                });
                if let Some(path) = path {
                    let key = format!("lib:{}", path.display());
                    if let Some(tex) = env.tex.get_file(env.ctx, &key, &path, 2.0) {
                        let aspect = tex.logical_w / tex.logical_h.max(1.0);
                        let (dw, dh) = if aspect >= thumb_box.width() / thumb_box.height() {
                            (thumb_box.width(), thumb_box.width() / aspect)
                        } else {
                            (thumb_box.height() * aspect, thumb_box.height())
                        };
                        let rect = Rect::from_center_size(thumb_box.center(), egui::vec2(dw, dh));
                        grid_painter.image(
                            tex.id,
                            view.vr(rect),
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
            }
            if self.shake.as_deref() == Some(item.md5.as_str()) {
                let _ = env.draw_builtin(
                    &grid_painter,
                    view,
                    "assets/ui/closeit.svg",
                    hit_box.max.x - 32.0,
                    hit_box.min.y - 4.0,
                    34.0,
                    33.0,
                    Color32::WHITE,
                );
            }
        }

        // Long-press on a custom asset card enters shake/delete mode after
        // 500 ms (official Library.selectAsset hold timer).
        if let Some((md5, start, at)) = self.hold.clone() {
            if !input.down || ptr.map(|p| p.distance(start) > 30.0).unwrap_or(true) {
                self.hold = None;
            } else if at.elapsed() >= std::time::Duration::from_millis(500) {
                self.hold = None;
                self.shake = Some(md5);
                env.play_ui_sound("tap.wav");
            } else {
                // Wake exactly when the 500 ms long-press threshold is reached.
                super::request_repaint_after(env.ctx, std::time::Duration::from_millis(500) - at.elapsed());
            }
        }
        if let (Some(p), Some(rect)) = (ptr, shake_rect) {
            if input.down && self.shake.is_some() {
                let _ = p;
                let _ = rect;
            }
        }

        if items.len() <= 1 {
            gfx::text(
                painter,
                view,
                grid.center().x,
                grid.center().y,
                Align2::CENTER_CENTER,
                "No items available.",
                18.0,
                Color32::from_rgb(120, 120, 120),
                false,
            );
        }

        if input.pressed {
            self.bar_consumed_click = false;
            if let (Some(idx), Some(rect)) = (hovered_item, hovered_rect) {
                let item = &items[idx];
                if idx >= 1 && idx < split_at && !item.md5.starts_with("custom_none") {
                    self.hold = Some((item.md5.clone(), rect.center(), std::time::Instant::now()));
                    let _ = input.ptr;
                }
            }
        }
        if input.released && !self.bar_consumed_click {
            if let Some(p) = ptr {
                if let Some(shaked) = self.shake.take() {
                    // Tapping the red X removes the custom asset from the list.
                    if let Some(rect) = shake_rect {
                        let badge = gfx::vrect(rect.max.x - 32.0, rect.min.y - 4.0, 34.0, 33.0);
                        if gfx::hit(badge, p) {
                            self.removed.insert(shaked.clone());
                            if self.selected.as_deref() == Some(shaked.as_str()) {
                                self.selected = None;
                            }
                            env.play_ui_sound("cut.wav");
                        }
                    }
                    return LibraryAction::None;
                }
                if gfx::hit(Self::cancel_rect(), p) {
                    return LibraryAction::Close;
                }
                if gfx::hit(Self::ok_rect(), p) {
                    if let Some(md5) = &self.selected {
                        if let Some(item) = items.iter().find(|it| &it.md5 == md5) {
                            if item.md5 == "none" {
                                return match self.kind {
                                    LibraryKind::Character => LibraryAction::Close,
                                    LibraryKind::Background => {
                                        LibraryAction::AddBackground(item.clone())
                                    }
                                };
                            }
                            return self.action_for(item);
                        }
                    }
                    return LibraryAction::Close;
                }
                if paintable && gfx::hit(Self::paint_rect(), p) {
                    return match self.kind {
                        LibraryKind::Background => {
                            let chosen = selected_item.clone().filter(|it| it.md5 != "none");
                            LibraryAction::PaintBackground(chosen)
                        }
                        LibraryKind::Character => {
                            let chosen = selected_item.clone().filter(|it| it.md5 != "none");
                            LibraryAction::PaintCharacter(chosen)
                        }
                    };
                }
                if let Some(idx) = hovered_item {
                    let item = &items[idx];
                    if self.selected.as_deref() == Some(item.md5.as_str()) {
                        if item.md5 == "none" {
                            return match self.kind {
                                LibraryKind::Character => LibraryAction::Close,
                                LibraryKind::Background => {
                                    LibraryAction::AddBackground(item.clone())
                                }
                            };
                        }
                        return self.action_for(item);
                    }
                    self.selected = Some(item.md5.clone());
                    env.play_ui_sound("tap.wav");
                    return LibraryAction::None;
                }
                if grid.contains(p) {
                    self.selected = None;
                }
            }
        }
        LibraryAction::None
    }
}

fn hit_with_margin(r: Rect, p: Pos2, m: f32) -> bool {
    p.x >= r.min.x - m && p.x <= r.max.x + m && p.y >= r.min.y - m && p.y <= r.max.y + m
}
