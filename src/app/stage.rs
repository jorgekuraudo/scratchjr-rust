//! Stage rendering and sprite hit-testing in ScratchJr's 480 x 360 coordinate
//! system.  The stage rectangle is passed in virtual-canvas coordinates so the
//! same code works for the editor and generated thumbnails.

use super::gfx::{self, Align2, View};
use super::UiEnv;
use crate::engine::Runtime;
use crate::model::{Project, Sprite, SpriteType, STAGE_HEIGHT, STAGE_WIDTH};
use eframe::egui::{self, Color32, Painter, Pos2, Rect};

pub fn sprite_screen_rect(s: &Sprite, stage: Rect) -> Rect {
    let w = s.w * s.scale;
    let h = s.h * s.scale;
    Rect::from_center_size(
        egui::pos2(stage.min.x + s.x, stage.min.y + s.y),
        egui::vec2(w, h),
    )
}

pub fn draw_stage(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    project_id: &str,
    project: &Project,
    runtime: &Runtime,
    stage: Rect,
    show_grid: bool,
    selected: Option<&str>,
    editing_text: Option<&str>,
) {
    // Original `.stage.normal`: a 1px 1px 3px #D0D1D2 drop shadow sits behind
    // the 480x360 content, with an outside 1px #D0D1D2 border. Paint it before
    // the clipped stage content so the translucent gray shadow never washes
    // out the background, sprites, or balloons.
    let outer = view.rect(
        stage.min.x - 1.0,
        stage.min.y - 1.0,
        STAGE_WIDTH + 2.0,
        STAGE_HEIGHT + 2.0,
    );
    let shadow = outer.translate(egui::vec2(1.5 * view.scale, 1.5 * view.scale));
    painter.rect_filled(
        shadow,
        0.0,
        Color32::from_rgba_unmultiplied(190, 190, 194, 130),
    );
    painter.rect_stroke(
        outer,
        0.0,
        egui::Stroke::new(1.0 * view.scale, Color32::from_rgb(208, 209, 210)),
        egui::StrokeKind::Outside,
    );
    let clipped = gfx::clip_painter(painter, view, stage);
    let screen_rect = view.vr(stage);
    clipped.rect_filled(screen_rect, 0.0, Color32::from_rgb(245, 242, 247));
    let page = project.data.page();
    if let Some(bg) = &page.background {
        let shown = env.draw_project_asset(
            &clipped,
            view,
            project_id,
            "backgrounds",
            bg,
            stage.min.x,
            stage.min.y,
            STAGE_WIDTH,
            STAGE_HEIGHT,
            Color32::WHITE,
        );
        if !shown {
            gfx::rect(
                &clipped,
                view,
                stage.min.x,
                stage.min.y,
                STAGE_WIDTH,
                STAGE_HEIGHT,
                Color32::from_rgb(214, 230, 238),
                None,
            );
            gfx::text(
                &clipped,
                view,
                stage.center().x,
                stage.center().y - 14.0,
                Align2::CENTER_CENTER,
                "Background artwork not found",
                16.0,
                Color32::from_rgb(92, 108, 118),
                true,
            );
            gfx::text(
                &clipped,
                view,
                stage.center().x,
                stage.center().y + 10.0,
                Align2::CENTER_CENTER,
                bg,
                13.0,
                Color32::from_rgb(110, 124, 134),
                false,
            );
        }
    }

    if show_grid {
        let grid_color = Color32::from_rgba_unmultiplied(179, 179, 179, 128);
        let mut x = 24.0;
        while x < STAGE_WIDTH {
            gfx::line(
                &clipped,
                view,
                egui::pos2(stage.min.x + x, stage.min.y),
                egui::pos2(stage.min.x + x, stage.max.y),
                1.0,
                grid_color,
            );
            x += 24.0;
        }
        let mut y = 24.0;
        while y < STAGE_HEIGHT {
            gfx::line(
                &clipped,
                view,
                egui::pos2(stage.min.x, stage.min.y + y),
                egui::pos2(stage.max.x, stage.min.y + y),
                1.0,
                grid_color,
            );
            y += 24.0;
        }
        // Row numbers 1..20 below the stage and column numbers 15..1 left of
        // it (official Grid.createNumbering, Roboto bold 11 #C9C9C9).
        let label = Color32::from_rgb(201, 201, 201);
        for i in 0..20 {
            gfx::text_family(
                painter,
                view,
                stage.min.x + 24.0 + i as f32 * 24.0 + 12.0,
                stage.max.y + 10.0,
                Align2::CENTER_CENTER,
                &format!("{}", i + 1),
                11.0,
                label,
                true,
                "roboto",
            );
        }
        for j in 0..15 {
            gfx::text_family(
                painter,
                view,
                stage.min.x - 12.0,
                stage.max.y - 24.0 - j as f32 * 24.0 + 10.0,
                Align2::CENTER_CENTER,
                &format!("{}", j + 1),
                11.0,
                label,
                true,
                "roboto",
            );
        }
        if let Some(sid) = selected {
            if let Some(spr) = page.sprite(sid) {
                let dx = spr.x + 12.0;
                let dy = spr.y - 12.0;
                let nx = (dx / 24.0).round();
                let ny = (dy / 24.0).round();
                let cx = stage.min.x + (nx - 1.0) * 24.0;
                let cy = stage.min.y + ny * 24.0;
                let cursor_fill = Color32::from_rgba_unmultiplied(40, 165, 218, 128);
                let cursor_stroke = Color32::from_rgb(101, 110, 115);
                gfx::rect(
                    painter,
                    view,
                    cx + 3.0,
                    cy + 3.0,
                    18.0,
                    18.0,
                    cursor_fill,
                    Some((1.2, cursor_stroke)),
                );
                if nx >= 1.0 && nx <= 20.0 {
                    let rx = stage.min.x + nx * 24.0;
                    gfx::rounded_rect(
                        painter,
                        view,
                        rx,
                        stage.max.y,
                        24.0,
                        22.0,
                        11.0,
                        Color32::from_rgb(106, 153, 193),
                        None,
                    );
                    gfx::text_family(
                        painter,
                        view,
                        rx + 12.0,
                        stage.max.y + 10.0,
                        Align2::CENTER_CENTER,
                        &format!("{}", nx as i32),
                        11.0,
                        Color32::WHITE,
                        true,
                        "roboto",
                    );
                }
                if ny >= 0.0 && ny <= 14.0 {
                    let ry = stage.min.y + ny * 24.0;
                    gfx::rounded_rect(
                        painter,
                        view,
                        stage.min.x - 24.0,
                        ry,
                        24.0,
                        24.0,
                        12.0,
                        Color32::from_rgb(106, 153, 193),
                        None,
                    );
                    gfx::text_family(
                        painter,
                        view,
                        stage.min.x - 12.0,
                        ry + 12.0,
                        Align2::CENTER_CENTER,
                        &format!("{}", 15 - ny as i32),
                        11.0,
                        Color32::WHITE,
                        true,
                        "roboto",
                    );
                }
            }
        }
    }

    // Draw sprites and text boxes in page/layer order.
    for spr in &page.sprites {
        if editing_text == Some(spr.id.as_str()) {
            continue;
        }
        match spr.kind {
            SpriteType::Text => {
                draw_text_sprite(&clipped, view, stage, spr, selected == Some(&spr.id))
            }
            SpriteType::Sprite => draw_character(&clipped, view, env, project_id, stage, spr),
        }
        let _ = (selected, &spr);
    }

    // Speech balloons above sprites.
    for spr in &page.sprites {
        if let Some(text) = &spr.balloon {
            if !text.is_empty() {
                draw_balloon(&clipped, view, stage, spr, text);
            }
        }
    }

    let _ = runtime;
}

fn character_corners(s: &Sprite, stage: Rect) -> [Pos2; 4] {
    let cx = stage.min.x + s.x;
    let cy = stage.min.y + s.y;
    let hw = s.w * s.scale / 2.0;
    let hh = s.h * s.scale / 2.0;
    let rad = s.angle.to_radians();
    let (sin, cos) = rad.sin_cos();
    let flip = if s.flip { -1.0 } else { 1.0 };
    let local = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    let mut pts = [egui::pos2(0.0, 0.0); 4];
    for (i, (lx, ly)) in local.iter().enumerate() {
        let lx = lx * flip;
        pts[i] = egui::pos2(cx + lx * cos - ly * sin, cy + lx * sin + ly * cos);
    }
    pts
}

fn draw_character(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    project_id: &str,
    stage: Rect,
    s: &Sprite,
) {
    // Visibility is driven by opacity: Hide sets `shown = false` immediately
    // while opacity fades out over several ticks (original `Prims.ShowHide`).
    if s.opacity <= 0.01 {
        return;
    }
    let Some(md5) = &s.md5 else {
        return;
    };
    let Some(path) = env.store.resolve_asset_path(project_id, "characters", md5) else {
        let r = sprite_screen_rect(s, stage);
        gfx::rounded_rect(
            painter,
            view,
            r.min.x,
            r.min.y,
            r.width(),
            r.height().max(20.0),
            8.0,
            Color32::from_rgb(232, 196, 196),
            Some((1.5, Color32::from_rgb(170, 90, 90))),
        );
        gfx::text(
            painter,
            view,
            r.center().x,
            r.center().y,
            Align2::CENTER_CENTER,
            &format!("missing: {md5}"),
            12.0,
            Color32::from_rgb(120, 60, 60),
            false,
        );
        return;
    };
    let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let key = format!("stage-char:{}:{filename}", path.display());
    let Some(tex) = env.tex.get_file(env.ctx, &key, &path, 2.0) else {
        return;
    };
    let corners = character_corners(s, stage).map(|p| view.p(p));
    let alpha = (s.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    gfx::image_quad(painter, tex, corners, Color32::from_white_alpha(alpha));
}

/// Approximate measurement of a rendered text sprite box in stage units.
/// Matches the `gfx::text_wrapped` wrapping width used when drawing.
pub fn text_sprite_size(s: &Sprite) -> (f32, f32) {
    let Some(t) = &s.text else {
        return (60.0, 40.0);
    };
    let font = (t.fontsize * s.scale).max(8.0);
    // Official recalculateText measures one line of bold Helvetica and never
    // wraps.  Estimate the Helvetica bold advance per character here; the
    // drawing path uses the real shaped width for centering.
    let text = t.text.split('\n').next().unwrap_or("");
    let units: f32 = text
        .chars()
        .map(|c| {
            if c.is_whitespace() {
                0.28
            } else if c.is_ascii_uppercase() || "MW".contains(c) {
                0.72
            } else {
                0.58
            }
        })
        .sum();
    let w = (units * font).round().max(10.0) + 2.0;
    let h = (font * 1.35).max(12.0);
    (w, h)
}

/// Screen/stage-space rectangle of a text sprite's selection frame.
pub fn text_sprite_rect(s: &Sprite, stage: Rect) -> Rect {
    let (w, h) = text_sprite_size(s);
    Rect::from_center_size(
        egui::pos2(stage.min.x + s.x, stage.min.y + s.y),
        egui::vec2(w, h),
    )
}

/// Bottom-right resize handle centre for the selected text sprite.
pub fn text_resize_handle(s: &Sprite, stage: Rect) -> Pos2 {
    text_sprite_rect(s, stage).max
}

pub fn hit_text_resize_handle(s: &Sprite, stage: Rect, pos: Pos2) -> bool {
    if !s.is_text() || !s.shown {
        return false;
    }
    let handle = text_resize_handle(s, stage);
    (pos.x - handle.x).abs() <= 12.0 && (pos.y - handle.y).abs() <= 12.0
}

fn draw_text_sprite(painter: &Painter, view: View, stage: Rect, s: &Sprite, _selected: bool) {
    let Some(t) = &s.text else {
        return;
    };
    if t.text.is_empty() {
        return;
    }
    let cx = stage.min.x + s.x;
    let cy = stage.min.y + s.y;
    let font = (t.fontsize * s.scale).max(8.0);
    // Official p.textsprite: Helvetica bold, single line, centered at the
    // sprite coordinates (no selection frame or resize handles).
    gfx::text_family(
        painter,
        view,
        cx,
        cy,
        Align2::CENTER_CENTER,
        t.text.split('\n').next().unwrap_or(""),
        font,
        gfx::hex_color(&t.color),
        true,
        "helvetica",
    );
}

fn draw_balloon(painter: &Painter, view: View, stage: Rect, s: &Sprite, text: &str) {
    // Official Sprite.openBalloon / drawBalloon: blue #28A5DA bubble with a
    // 1px white outline, tail part of the SVG, white bold Verdana 14 text,
    // anchored above the sprite and clamped at y >= 2 (tail then slides).
    let font_size = 14.0f32;
    let measure = |t: &str| {
        painter
            .layout_no_wrap(
                t.to_string(),
                egui::FontId::new(
                    (font_size * view.scale).max(1.0),
                    gfx::font_family_named("verdana", true),
                ),
                Color32::WHITE,
            )
            .size()
            .x
            / view.scale
    };
    // Wrap by words/characters inside the 190 px text column (200 - 10).
    let max_text_w = 190.0f32;
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if measure(&cand) <= max_text_w || cur.is_empty() && measure(word) <= max_text_w {
            cur = cand;
            continue;
        }
        if !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
        }
        if measure(word) <= max_text_w {
            cur = word.to_string();
        } else {
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut test = chunk.clone();
                test.push(ch);
                if measure(&test) > max_text_w && !chunk.is_empty() {
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(ch);
            }
            cur = chunk;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    let widest = lines.iter().map(|l| measure(l)).fold(0.0f32, f32::max);
    let w = (widest + 10.0).clamp(36.0, 210.0).round();
    let p_w = w - 5.0;
    let text_h = lines.len() as f32 * (font_size * 1.2);
    let h = (text_h + 12.0 + 7.0).round();
    let sprite_top = stage.min.y + s.y - s.h * s.scale * 0.5;
    let sprite_cx = stage.min.x + s.x;
    let offset = sprite_cx - w / 2.0;
    let dx = if offset < 0.0 {
        0.0
    } else if offset + w > 480.0 {
        478.0 - w
    } else {
        offset
    }
    .round();
    let dy = (sprite_top - h).max(2.0);
    let curve = 6.0f32;
    let side2 = (sprite_cx - (stage.min.x + dx)).clamp(20.0, (w - 1.0) - 20.0);
    let body_h = h - 7.0;
    let body = gfx::vrect(stage.min.x + dx, stage.min.y + dy, w, body_h);
    gfx::rounded_rect(
        painter,
        view,
        body.min.x,
        body.min.y,
        w,
        body_h,
        curve,
        Color32::from_rgb(40, 165, 218),
        Some((1.0, Color32::WHITE)),
    );
    // Tail (7 px tall) attached under the body at side2.
    let tail_cx = stage.min.x + dx + side2;
    let tail_top = stage.min.y + dy + body_h - 1.0;
    let tri = vec![
        view.pt(tail_cx - 7.0, tail_top),
        view.pt(tail_cx + 7.0, tail_top),
        view.pt(tail_cx, tail_top + 8.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        tri,
        Color32::from_rgb(40, 165, 218),
        egui::Stroke::new(1.0 * view.scale, Color32::WHITE),
    ));
    // Cover the stroke seam along the tail root then re-stroke the side lips.
    let seam = gfx::vrect(tail_cx - 6.0, tail_top - 1.0, 12.0, 2.0);
    painter.rect_filled(
        view.vr(seam),
        0.0,
        Color32::from_rgb(40, 165, 218),
    );
    let body_cx = body.min.x + p_w / 2.0 + 2.5;
    let body_cy = body.min.y + 2.0 + (body_h - 2.0) / 2.0;
    gfx::text_wrapped_family(
        painter,
        view,
        body_cx,
        body_cy,
        Align2::CENTER_CENTER,
        text,
        font_size,
        Color32::WHITE,
        true,
        p_w - 10.0,
        0.0,
        "verdana",
    );
}

fn asset_alpha(path: &std::path::Path) -> Option<std::sync::Arc<(u32, u32, Vec<u8>)>> {
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, Option<Arc<(u32, u32, Vec<u8>)>>>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let key = path.to_string_lossy().to_string();
    if let Some(v) = cache.lock().unwrap().get(&key) {
        return v.clone();
    }
    let val = std::fs::read(path).ok().and_then(|bytes| {
        let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        crate::assets::rasterize(filename, &bytes, 1.0).ok().map(|img| {
            let mut alpha = Vec::with_capacity((img.width * img.height) as usize);
            for px in img.pixels.chunks_exact(4) {
                alpha.push(px[3]);
            }
            Arc::new((img.width, img.height, alpha))
        })
    });
    cache.lock().unwrap().insert(key, val.clone());
    val
}

/// Return the topmost visible sprite under `pos` (virtual canvas coordinates).
/// Characters are tested against their artwork alpha (official
/// `Sprite.verifyHit` working-canvas sampling), not just their bounding box.
pub fn hit_sprite(
    project: &Project,
    project_id: &str,
    store: &crate::storage::AppStore,
    stage: Rect,
    pos: Pos2,
) -> Option<usize> {
    let page = project.data.page();
    for (idx, s) in page.sprites.iter().enumerate().rev() {
        if !s.shown || s.opacity < 0.05 {
            continue;
        }
        let px = pos.x - stage.min.x;
        let py = pos.y - stage.min.y;
        if s.is_text() {
            let (w, h) = text_sprite_size(s);
            if (px - s.x).abs() <= w / 2.0 && (py - s.y).abs() <= h / 2.0 {
                return Some(idx);
            }
            continue;
        }
        let dx = px - s.x;
        let dy = py - s.y;
        let rad = (-s.angle).to_radians();
        let (sin, cos) = rad.sin_cos();
        let mut lx = dx * cos - dy * sin;
        let ly = dx * sin + dy * cos;
        if s.flip {
            lx = -lx;
        }
        let sw = s.w * s.scale;
        let sh = s.h * s.scale;
        if lx.abs() > sw / 2.0 || ly.abs() > sh / 2.0 {
            continue;
        }
        let hit = s.md5.as_ref().and_then(|md5| {
            let path = store.resolve_asset_path(project_id, "characters", md5)?;
            let alpha = asset_alpha(&path)?;
            let (iw, ih, data) = &*alpha;
            let u = (lx / sw + 0.5).clamp(0.0, 0.999);
            let v = (ly / sh + 0.5).clamp(0.0, 0.999);
            let ix = ((u * *iw as f32) as u32).min(iw - 1);
            let iy = ((v * *ih as f32) as u32).min(ih - 1);
            data.get((iy * *iw + ix) as usize).copied()
        });
        if hit.unwrap_or(255) > 24 {
            return Some(idx);
        }
    }
    None
}

/// Clamp a dragged sprite centre to the stage edges, like `Stage.wrapChar`
/// does while a thumbnail is being dragged (no torus wrap during editing).
pub fn clamp_drag_position(s: &Sprite, x: f32, y: f32) -> (f32, f32) {
    if s.is_text() {
        let max_x = if s.cx > 480.0 { s.cx } else { 480.0 };
        let min_x = if s.cx > 480.0 { 480.0 - s.cx } else { 0.0 };
        (x.clamp(min_x + 1.0, max_x - 1.0), y.clamp(1.0, 359.0))
    } else {
        (x.clamp(0.0, 479.5), y.clamp(0.0, 359.5))
    }
}
