//! Block artwork, palette layout and script-workspace geometry.
//!
//! Artwork comes from the original ScratchJr `assets/blocks`,
//! `assets/blockicons`, `assets/categories` and `assets/eh` folders.  Positions
//! follow the dock rules in `Block.resolveDocks` / `Scripts.getDockDxDy`.

use super::gfx::{self, Align2, View};
use super::UiEnv;
use crate::assets::MediaLibrary;
use crate::blocks::{Arg, Block, BlockKind, Script, MESSAGE_COLORS, PALETTES};
use crate::model::{Page, Sprite};
use eframe::egui::{self, Color32, Painter, Pos2, Rect};

pub const PAL_SCALE: f32 = 0.75;
pub const PALETTE_X: f32 = 354.0;
pub const PALETTE_Y: f32 = 470.0;
pub const PALETTE_H: f32 = 64.0;
pub const PALETTE_START_X: f32 = 364.0;
pub const PALETTE_START_Y: f32 = 475.0;
pub const SCRIPTS_Y: f32 = 534.0;
/// Distance between palette blocks: original `betweenblocks = 90 * 0.75`.
pub const PALETTE_STEP: f32 = 67.5;
pub const PALETTE_SPACER: f32 = 22.5;
/// Repeat blocks use `blockscale * 0.65` in the original Palette.js.
pub const REPEAT_PAL_SCALE: f32 = 0.65;
pub const NOTCH: f32 = 11.0;
pub const REPEAT_INSET_X: f32 = 35.0;
pub const REPEAT_BASE_W: f32 = 176.0;
pub const REPEAT_BASE_H: f32 = 82.0;

/// Whether `kind` is drawn and laid out as a C-shaped block (a real Repeat,
/// or the temporary grey caret repeat used by the live drag preview).
pub fn is_cblock_kind(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Repeat | BlockKind::CaretRepeat)
}

/// Logical size used by docking/layout.  Caret blocks use the official
/// `Block.getWidth/getHeight` dimensions, which differ from their raw SVG
/// artwork (caretstart/end are 84 wide on the layout canvas).
fn layout_size(kind: BlockKind) -> (f32, f32) {
    match kind {
        BlockKind::CaretStart | BlockKind::CaretEnd => (84.0, 66.0),
        other => other.size(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaletteItem {
    Block { kind: BlockKind, arg: Arg },
    Spacer,
    Record,
}

#[derive(Clone, Debug)]
pub struct PaletteCell {
    pub item: PaletteItem,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub block_scale: f32,
}

/// Build the palette contents for a category.  This mirrors
/// `Palette.selectCategory`, including dynamic sound blocks, the record slot,
/// and `go to page` blocks for all other pages in Flow.
pub fn palette_items(
    category: usize,
    sprite: Option<&Sprite>,
    pages: &[Page],
    current_page: &str,
    media: &MediaLibrary,
) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    if let Some(palette) = PALETTES.get(category) {
        for name in *palette {
            if name.is_empty() {
                items.push(PaletteItem::Spacer);
                continue;
            }
            if let Some(kind) = BlockKind::from_name(name) {
                items.push(PaletteItem::Block {
                    kind,
                    arg: kind.default_arg(),
                });
            }
        }
    }
    if category == 3 {
        if let Some(spr) = sprite {
            for (i, snd) in spr.sounds.iter().enumerate() {
                if media.sounds.contains(snd) {
                    items.push(PaletteItem::Block {
                        kind: BlockKind::PlaySnd,
                        arg: Arg::Str(snd.clone()),
                    });
                } else {
                    items.push(PaletteItem::Block {
                        kind: BlockKind::PlayUserSnd,
                        arg: Arg::Num(i as f64),
                    });
                }
            }
            if spr.sounds.len() < 6 {
                items.push(PaletteItem::Record);
            }
        }
    }
    if category == 5 {
        for page in pages {
            if page.id == current_page {
                continue;
            }
            items.push(PaletteItem::Block {
                kind: BlockKind::GotoPage,
                arg: Arg::Num(page.num as f64),
            });
        }
    }
    items
}

impl PaletteItem {
    pub fn block(&self) -> Option<Block> {
        match self {
            PaletteItem::Block { kind, arg } => Some(Block::with_arg(*kind, arg.clone())),
            _ => None,
        }
    }

    pub fn base_width(&self) -> f32 {
        match self {
            PaletteItem::Block { kind, .. } => kind.size().0,
            PaletteItem::Spacer => 22.0,
            PaletteItem::Record => 54.0,
        }
    }

    pub fn base_height(&self) -> f32 {
        match self {
            PaletteItem::Block { kind, .. } => kind.size().1 + 12.0,
            PaletteItem::Spacer => 0.0,
            PaletteItem::Record => 54.0,
        }
    }
}

/// Lay palette items out left-to-right with the original fixed horizontal
/// step (`90 * blockscale`), shrinking nothing on the dynamic sound/page
/// categories because those are bounded to fit the strip.
pub fn layout_palette(items: &[PaletteItem]) -> (Vec<PaletteCell>, f32) {
    let mut cells = Vec::new();
    let mut x = PALETTE_START_X;
    for item in items {
        match item {
            PaletteItem::Spacer => {
                x += PALETTE_SPACER;
            }
            PaletteItem::Record => {
                cells.push(PaletteCell {
                    item: item.clone(),
                    x,
                    y: PALETTE_START_Y,
                    w: 50.0,
                    h: 50.0,
                    block_scale: PAL_SCALE,
                });
                x += PALETTE_STEP;
            }
            PaletteItem::Block { kind, .. } => {
                let scale = if matches!(kind, BlockKind::Repeat) {
                    REPEAT_PAL_SCALE
                } else {
                    PAL_SCALE
                };
                let (bw, bh) = kind.size();
                cells.push(PaletteCell {
                    item: item.clone(),
                    x,
                    y: PALETTE_START_Y,
                    w: bw * scale,
                    h: bh * scale + 12.0,
                    block_scale: scale,
                });
                x += PALETTE_STEP;
            }
        }
    }
    (cells, PAL_SCALE)
}

/// Draw the six category tabs and the palette strip.  Returns nothing; caller
/// handles clicks using [`palette_category_rect`] and [`layout_palette`].
pub fn draw_palette_chrome(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    category: usize,
    hover_ptr: Option<Pos2>,
    cells: &[PaletteCell],
    project_id: &str,
    _project: &crate::model::Project,
    can_undo: bool,
    can_redo: bool,
    pointer_down: bool,
) {
    // The original category selector sits on a painted 354 x 66 tray image
    // (`categoryimage.svg`, drawn at 50 % of its 708 x 132 artboard).
    if !env.draw_builtin(
        painter,
        view,
        "assets/categories/categoryimage.svg",
        0.0,
        PALETTE_Y,
        PALETTE_X,
        66.0,
        Color32::WHITE,
    ) {
        gfx::rect(
            painter,
            view,
            0.0,
            PALETTE_Y,
            PALETTE_X,
            PALETTE_H,
            Color32::from_rgb(232, 236, 240),
            None,
        );
    }
    // Colored strip carries the selected category's background color.
    let fill = gfx::hex_color(crate::blocks::CATEGORY_COLORS[category]);
    let strip_screen = view.rect(PALETTE_X, PALETTE_Y, 1024.0 - PALETTE_X, PALETTE_H);
    painter.rect_filled(strip_screen, 0.0, fill);

    // Six 51 x 57 tab icons at left = 15 + i * 54.
    for i in 0..6 {
        let r = palette_category_rect(i);
        let selected = i == category;
        let hovered = hover_ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
        let asset = if selected {
            crate::blocks::CATEGORY_ICONS_ON[i]
        } else {
            crate::blocks::CATEGORY_ICONS_OFF[i]
        };
        let rel = format!("assets/categories/{asset}");
        let tint = if hovered && !selected {
            Color32::from_rgb(255, 250, 240)
        } else {
            Color32::WHITE
        };
        if !env.draw_builtin(
            painter,
            view,
            &rel,
            r.min.x,
            r.min.y,
            r.width(),
            r.height(),
            tint,
        ) {
            gfx::rounded_rect(
                painter,
                view,
                r.min.x + 4.0,
                r.min.y + 5.0,
                r.width() - 8.0,
                r.height() - 10.0,
                9.0,
                if selected {
                    gfx::hex_color(crate::blocks::CATEGORY_COLORS[i])
                } else {
                    Color32::from_rgb(249, 231, 198)
                },
                Some((1.5, Color32::from_rgb(170, 130, 82))),
            );
            gfx::text(
                painter,
                view,
                r.center().x,
                r.center().y,
                Align2::CENTER_CENTER,
                &format!("{}", i + 1),
                17.0,
                Color32::from_rgb(80, 60, 40),
                true,
            );
        }
    }

    // Blocks in the strip.
    for cell in cells {
        match &cell.item {
            PaletteItem::Block { kind, arg } => {
                let block = Block::with_arg(*kind, arg.clone());
                draw_block_full(
                    painter,
                    view,
                    env,
                    project_id,
                    &block,
                    cell.x,
                    cell.y,
                    cell.block_scale,
                    BlockDrawMode {
                        palette: true,
                        shadow: true,
                        highlight: false,
                        arg_labels_only: true,
                    },
                );
            }
            PaletteItem::Record => {
                // Official BlockSpecs.mic artwork: assets/ui/recordslot.svg
                // (green 3D block with baked white microphone).
                let r = gfx::vrect(cell.x, cell.y, cell.w, cell.h);
                if !env.draw_builtin(
                    painter,
                    view,
                    "assets/ui/recordslot.svg",
                    r.min.x,
                    r.min.y,
                    r.width(),
                    r.height(),
                    Color32::WHITE,
                ) {
                    gfx::rounded_rect(
                        painter,
                        view,
                        r.min.x,
                        r.min.y,
                        r.width(),
                        r.height(),
                        10.0,
                        Color32::from_rgb(72, 204, 126),
                        Some((1.8, Color32::from_rgb(64, 160, 104))),
                    );
                }
            }
            PaletteItem::Spacer => {}
        }
    }

    // Undo / redo buttons on the right side of the strip.  The original
    // switch is between `undoOff/redoOff` and the blue `undoOn/redoOn` art.
    // Undo / redo (official .controlundo right 1vh => x 916, y 477):
    // enabled = blue art, disabled = undoOff/redoOff at opacity 0.5,
    // pressed = undopressed/redopressed.
    for (i, &(can, role)) in [(can_undo, 0usize), (can_redo, 1usize)].iter().enumerate() {
        let x = 916.0 + i as f32 * 50.0;
        let y = PALETTE_Y + 7.0;
        let r = gfx::vrect(x, y, 50.0, 50.0);
        let down = hover_ptr.map(|p| gfx::hit(r, p)).unwrap_or(false) && pointer_down;
        let asset = if role == 0 {
            if can {
                if down { "assets/undo/undopressed.svg" } else { "assets/undo/undo.svg" }
            } else {
                "assets/undo/undoOff.svg"
            }
        } else if can {
            if down { "assets/undo/redopressed.svg" } else { "assets/undo/redo.svg" }
        } else {
            "assets/undo/redoOff.svg"
        };
        let tint = if can {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(128)
        };
        let _ = env.draw_builtin(painter, view, asset, x, y, 50.0, 50.0, tint);
    }

    // Papercut edge: 3 px white lip, then 7 px tiled papercut.png texture,
    // with the official 0 2px 6px #333 shadow underneath.
    painter.rect_filled(view.rect(0.0, SCRIPTS_Y, 1024.0, 3.0), 0.0, Color32::WHITE);
    for (i, tx) in (0..1024).step_by(128).enumerate() {
        let _ = (i, tx);
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/categories/papercut.png",
            tx as f32,
            SCRIPTS_Y,
            128.0,
            7.0,
            Color32::WHITE,
        );
    }
    // Soft 6px shadow band under the paper edge.
    for k in 0..6 {
        let a = (46.0 * (1.0 - k as f32 / 6.0)) as u8;
        painter.rect_filled(
            view.rect(0.0, SCRIPTS_Y + 2.0 + k as f32, 1024.0, 1.0),
            0.0,
            Color32::from_rgba_unmultiplied(51, 51, 51, a),
        );
    }
}

pub fn palette_category_rect(i: usize) -> Rect {
    gfx::vrect(15.0 + i as f32 * 54.0, PALETTE_Y, 51.0, 57.0)
}
#[derive(Clone, Copy, Debug)]
pub struct BlockDrawMode {
    pub palette: bool,
    pub shadow: bool,
    pub highlight: bool,
    pub arg_labels_only: bool,
}

/// Computed horizontal and vertical stretch for a C-shaped repeat block, using
/// the same rubber-band rules as `Block.redrawSelf` / `Scripts.layoutCshape`.
pub fn repeat_extents(b: &Block) -> (f32, f32) {
    if !is_cblock_kind(b.kind) {
        return layout_size(b.kind);
    }
    let mut hr = 0.0f32;
    let mut max_child_h = 0.0f32;
    if let Some(first) = b.inside.first() {
        for c in &b.inside {
            max_child_h = max_child_h.max(block_total_height(c));
        }
        if let Some(last) = b.inside.last() {
            let last_w = block_total_width(last);
            hr = (last_w + (last.dx - first.dx) - 76.0).max(0.0);
        }
    }
    let vr = (max_child_h - 66.0).max(0.0);
    (REPEAT_BASE_W + hr, REPEAT_BASE_H + vr)
}

pub fn block_total_width(b: &Block) -> f32 {
    repeat_extents(b).0
}

pub fn block_total_height(b: &Block) -> f32 {
    repeat_extents(b).1
}

/// The official `Block.redrawShape` 9-slice draw for repeat artwork.
///
/// Base source is 176 x 82 (left cap 92, right cap 83, 1 px stretch column).
/// The top cap (29 px) and bottom C legs (53 px) never stretch vertically; a
/// nested repeat instead inserts extra height into the two 1 px side strips
/// (`vrubberband = max child height - 66`).  Width does the same horizontally
/// with the top strip's 1 px column stretched by `hrubberband`.  All slice
/// coordinates are scaled by `scale`, so palette repeat blocks (0.65) are not
/// mangled by unscaled 92/83 px cuts.
///
/// `w`/`h` are unscaled virtual block extents (176 + hr, 82 + vr).
#[allow(clippy::too_many_arguments)]
fn draw_repeat_image(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    rel: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    shadow: bool,
) {
    let key = format!("builtin:{rel}");
    let path = env.assets.join(rel);
    let Some(tex) = env.tex.get_file(env.ctx, &key, &path, 2.0) else {
        gfx::rounded_rect(
            painter,
            view,
            x,
            y,
            w * scale,
            h * scale,
            12.0,
            Color32::from_rgb(214, 62, 62),
            Some((2.0, Color32::from_rgb(140, 34, 34))),
        );
        return;
    };
    let tint = if shadow {
        Color32::from_white_alpha(120)
    } else {
        Color32::WHITE
    };
    let hr = (w - REPEAT_BASE_W).max(0.0);
    let vr = (h - REPEAT_BASE_H).max(0.0);
    // tiny-skia source is 176x82 for repeat.png and 175x82 for
    // shadowRepeat.png.  resvg 2x gives a double-resolution texture, but UVs
    // stay relative to the logical source dimensions.
    let src_w = if shadow { 175.0 } else { 176.0 };
    let src_h = 82.0f32;
    let draw_part = |p: &Painter,
                     dst_x: f32,
                     dst_y: f32,
                     dst_w: f32,
                     dst_h: f32,
                     src_x: f32,
                     src_y: f32,
                     src_w_part: f32,
                     src_h_part: f32| {
        if dst_w <= 0.0 || dst_h <= 0.0 || src_w_part <= 0.0 || src_h_part <= 0.0 {
            return;
        }
        let u0 = src_x / src_w;
        let v0 = src_y / src_h;
        let u1 = (src_x + src_w_part) / src_w;
        let v1 = (src_y + src_h_part) / src_h;
        let rect = view.rect(
            x + dst_x * scale,
            y + dst_y * scale,
            dst_w * scale,
            dst_h * scale,
        );
        p.image(
            tex.id,
            rect,
            Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1)),
            tint,
        );
    };
    let right_src_w = (src_w - 93.0).max(0.0);
    // Top strip (29 px tall): fixed left cap, stretched 1 px middle column,
    // fixed right cap.
    draw_part(painter, 0.0, 0.0, 92.0, 29.0, 0.0, 0.0, 92.0, 29.0);
    if hr > 0.0 {
        draw_part(painter, 92.0, 0.0, hr, 29.0, 92.0, 0.0, 1.0, 29.0);
    }
    draw_part(
        painter,
        92.0 + hr,
        0.0,
        83.0,
        29.0,
        93.0,
        0.0,
        right_src_w,
        29.0,
    );
    // Side strips: 1 px-high slices stretched vertically by vr.
    if vr > 0.0 {
        draw_part(painter, 0.0, 29.0, 92.0, vr, 0.0, 29.0, 92.0, 1.0);
        draw_part(
            painter,
            92.0 + hr,
            29.0,
            83.0,
            vr,
            93.0,
            29.0,
            right_src_w,
            1.0,
        );
    }
    // Bottom C legs (53 px tall): no middle section (the cavity is open).
    draw_part(painter, 0.0, 29.0 + vr, 45.0, 53.0, 0.0, 29.0, 45.0, 53.0);
    draw_part(
        painter,
        92.0 + hr,
        29.0 + vr,
        83.0,
        53.0,
        93.0,
        29.0,
        right_src_w,
        53.0,
    );
}

/// Draw the translucent grey C-shaped insertion preview used when an empty
/// repeat block is dragged near an existing chain (`caretrepeat.png`, 9-sliced
/// to the enclosed chain extents like the official `Block.redrawShape`).
pub fn draw_caret_repeat(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    draw_repeat_image(
        painter,
        view,
        env,
        "assets/blocks/caretrepeat.png",
        x,
        y,
        w,
        h,
        1.0,
        false,
    );
}

/// Draw a block (with shadow, shape, highlight, icon and argument) at virtual
/// top-left `(x, y)` and scale.
#[allow(clippy::too_many_arguments)]
pub fn draw_block_full(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    _project_id: &str,
    block: &Block,
    x: f32,
    y: f32,
    scale: f32,
    mode: BlockDrawMode,
) {
    let (w, h) = repeat_extents(block);
    if block.kind.is_caret() {
        // Official caret blocks draw only their grey silhouette (no shadow,
        // highlight, icon or argument) and are never hit-tested.
        let rel = match block.kind {
            BlockKind::CaretStart => "assets/blocks/caretstart.svg",
            BlockKind::CaretEnd => "assets/blocks/caretend.svg",
            BlockKind::CaretCmd => "assets/blocks/caretcmd.svg",
            BlockKind::CaretRepeat => {
                draw_repeat_image(
                    painter,
                    view,
                    env,
                    "assets/blocks/caretrepeat.png",
                    x,
                    y,
                    w,
                    h,
                    scale,
                    false,
                );
                return;
            }
            _ => return,
        };
        // Artwork keeps its natural SVG pixel dimensions.
        let (iw, ih) = match block.kind {
            BlockKind::CaretStart => (85.0, 66.0),
            _ => (76.0, 66.0),
        };
        let _ = env.draw_builtin(
            painter,
            view,
            rel,
            x,
            y,
            iw * scale,
            ih * scale,
            Color32::WHITE,
        );
        return;
    }
    let shape = block.kind.shape();
    let rel_shape = format!("assets/blocks/{}", shape.asset());
    let shadow_offset = 2.0f32;

    if mode.shadow {
        let rel_shadow = format!("assets/blocks/{}", shape.shadow());
        if block.kind == BlockKind::Repeat {
            draw_repeat_image(
                painter,
                view,
                env,
                &rel_shadow,
                x - 1.0 * scale + 2.0,
                y + shadow_offset + 2.0,
                w,
                h,
                scale,
                true,
            );
        } else {
            let key = format!("builtin:{rel_shadow}");
            if let Some(tex) = env
                .tex
                .get_file(env.ctx, &key, &env.assets.join(&rel_shadow), 2.0)
            {
                gfx::image_v(
                    painter,
                    view,
                    tex,
                    x - 1.5 * scale + 2.0,
                    y + shadow_offset + 2.0,
                    w * scale,
                    h * scale,
                    Color32::from_white_alpha(105),
                );
            }
        }
    }

    if block.kind == BlockKind::Repeat {
        draw_repeat_image(
            painter,
            view,
            env,
            &rel_shape,
            x,
            y,
            w,
            h,
            scale,
            false,
        );
        if mode.highlight {
            let rel_hi = format!("assets/blocks/{}", shape.highlight());
            if env.assets.join(&rel_hi).is_file() {
                draw_repeat_image(
                    painter,
                    view,
                    env,
                    &rel_hi,
                    x,
                    y,
                    w,
                    h,
                    scale,
                    false,
                );
            }
        }
    } else {
        let key = format!("builtin:{rel_shape}");
        let path = env.assets.join(&rel_shape);
        if let Some(tex) = env.tex.get_file(env.ctx, &key, &path, 2.0) {
            gfx::image_v(
                painter,
                view,
                tex,
                x,
                y,
                w * scale,
                h * scale,
                Color32::WHITE,
            );
        } else {
            gfx::rounded_rect(
                painter,
                view,
                x,
                y,
                w * scale,
                h * scale,
                9.0,
                Color32::from_rgb(90, 150, 200),
                Some((2.0, Color32::from_rgb(40, 80, 120))),
            );
        }
        if mode.highlight {
            let rel_hi = format!("assets/blocks/{}", shape.highlight());
            if env.assets.join(&rel_hi).is_file() {
                let key = format!("builtin:{rel_hi}");
                if let Some(tex) = env
                    .tex
                    .get_file(env.ctx, &key, &env.assets.join(&rel_hi), 2.0)
                {
                    gfx::image_v(
                        painter,
                        view,
                        tex,
                        x,
                        y,
                        w * scale,
                        h * scale,
                        Color32::WHITE,
                    );
                }
            }
        }
    }

    // Icon overlay.
    if let Some(icon) = block_icon_name(block) {
        let rel = format!("assets/blockicons/{icon}");
        // Official `Block.drawIcon` / `redrawRepeat` gives the repeat icon a
        // 76 x 66 canvas pinned to the right leg (left = w - 78, top = h - 82).
        // The icon artwork is a fixed 76 x 66 SVG; it must not be stretched to
        // the repeat block's 176 x 82 body.
        let (ix, iy, iw, ih) = if block.kind == BlockKind::Repeat {
            (
                x + (w - 78.0) * scale,
                y + (h - 82.0) * scale,
                76.0 * scale,
                66.0 * scale,
            )
        } else {
            (x, y, w * scale, h * scale)
        };
        let _ = env.draw_builtin(painter, view, &rel, ix, iy, iw, ih, Color32::WHITE);
    }

    // Argument visuals.
    draw_block_arg(painter, view, env, block, x, y, scale, w, h, mode);
}

fn block_icon_name(block: &Block) -> Option<String> {
    let color = match &block.arg {
        Arg::Str(s) if MESSAGE_COLORS.contains(&s.as_str()) => s.clone(),
        _ => "Orange".to_string(),
    };
    let name = match block.kind {
        BlockKind::OnMessage => format!("LetterGet_{color}.svg"),
        BlockKind::Message => format!("LetterSend_{color}.svg"),
        BlockKind::SetSpeed => {
            let idx = block.arg.as_int().unwrap_or(1).clamp(0, 2);
            format!("speed{idx}.svg")
        }
        other => other.icon()?.to_string(),
    };
    Some(name)
}

#[allow(clippy::too_many_arguments)]
fn draw_block_arg(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    block: &Block,
    x: f32,
    y: f32,
    scale: f32,
    w: f32,
    h: f32,
    mode: BlockDrawMode,
) {
    let kind = block.kind;
    let arg_type = kind.arg_type();
    let palette = mode.palette;
    let text_dark = Color32::from_rgb(48, 48, 48);
    let text_light = Color32::from_rgb(255, 255, 255);

    match arg_type {
        crate::blocks::ArgType::None => {}
        crate::blocks::ArgType::Number | crate::blocks::ArgType::Text => {
            let text = block.arg.as_string();
            let is_text = arg_type == crate::blocks::ArgType::Text;
            if palette {
                // Palette labels use the original `Number-01.png` /
                // `Text-01.png` pill artwork and 12px Verdana regular text in
                // #77787b (see BlockArg.addLabel).
                let (dx, dy, lw, lh) = if kind == BlockKind::Repeat {
                    (w - 60.0, h - 10.0, 36.0, 17.0)
                } else if is_text {
                    (8.0, 57.0, 53.0, 17.0)
                } else {
                    (16.0, 57.0, 36.0, 17.0)
                };
                let lx = x + dx * scale;
                let ly = y + dy * scale;
                let sw = lw * scale;
                let sh = lh * scale;
                let asset = if is_text {
                    "assets/misc/Text-01.png"
                } else {
                    "assets/misc/Number-01.png"
                };
                if !env.draw_builtin(painter, view, asset, lx, ly, sw, sh, Color32::WHITE) {
                    gfx::rounded_rect(
                        painter,
                        view,
                        lx,
                        ly,
                        sw,
                        sh,
                        8.0 * scale,
                        Color32::from_rgb(255, 255, 255),
                        Some((2.0 * scale, Color32::from_rgb(192, 194, 195))),
                    );
                }
                let size = 12.0 * scale;
                let shown = truncate_for_width(
                    painter,
                    view,
                    &text,
                    size,
                    false,
                    (lw - 5.0).max(6.0) * scale,
                );
                gfx::text(
                    painter,
                    view,
                    lx + sw * 0.5,
                    ly + sh * 0.5,
                    Align2::CENTER_CENTER,
                    &shown,
                    size,
                    Color32::from_rgb(119, 120, 123),
                    false,
                );
            } else {
                let fr = arg_field_rect(block, x, y, scale);
                // Script argument fields mirror `.numfield` / `.textfield`:
                // white fill, 2px #c0c2c3 border, #77787b Verdana text.
                let (radius, border) = if is_text {
                    (6.0 * scale, 2.0 * scale)
                } else {
                    (12.0 * scale, 2.0 * scale)
                };
                gfx::rounded_rect(
                    painter,
                    view,
                    fr.min.x,
                    fr.min.y,
                    fr.width(),
                    fr.height(),
                    radius,
                    Color32::from_rgb(255, 255, 255),
                    Some((border, Color32::from_rgb(192, 194, 195))),
                );
                let size = 14.0 * scale;
                let shown =
                    truncate_for_width(painter, view, &text, size, false, fr.width() - 6.0 * scale);
                gfx::text(
                    painter,
                    view,
                    fr.center().x,
                    fr.center().y - 0.2 * scale,
                    Align2::CENTER_CENTER,
                    &shown,
                    size,
                    Color32::from_rgb(119, 120, 123),
                    false,
                );
            }
        }
        crate::blocks::ArgType::MessageMenu | crate::blocks::ArgType::SpeedMenu => {
            // Menu icon is already drawn via block_icon_name.
        }
        crate::blocks::ArgType::SoundName | crate::blocks::ArgType::RecordedSound => {
            let r = arg_field_rect(block, x, y, scale);
            let recorded = arg_type == crate::blocks::ArgType::RecordedSound;
            if recorded {
                gfx::circle(
                    painter,
                    view,
                    r.center().x,
                    r.center().y,
                    r.height() * 0.58,
                    Color32::from_rgb(250, 250, 250),
                    Some((1.8 * scale, Color32::from_rgb(125, 125, 125))),
                );
                let label = block.arg.as_string();
                gfx::text(
                    painter,
                    view,
                    r.center().x,
                    r.center().y - 0.5 * scale,
                    Align2::CENTER_CENTER,
                    &label,
                    14.0 * scale,
                    text_dark,
                    true,
                );
            } else {
                gfx::rounded_rect(
                    painter,
                    view,
                    r.min.x,
                    r.min.y,
                    r.width(),
                    r.height(),
                    8.0 * scale,
                    Color32::from_rgb(250, 250, 250),
                    Some((1.3 * scale, Color32::from_rgb(150, 150, 150))),
                );
                let stem = block.arg.as_string();
                let stem = stem.rsplit('/').next().unwrap_or(&stem);
                let stem = stem.split('.').next().unwrap_or(stem);
                let shown = truncate_for_width(
                    painter,
                    view,
                    stem,
                    11.0 * scale,
                    true,
                    r.width() - 4.0 * scale,
                );
                gfx::text(
                    painter,
                    view,
                    r.center().x,
                    r.center().y - 0.5 * scale,
                    Align2::CENTER_CENTER,
                    &shown,
                    11.0 * scale,
                    text_dark,
                    true,
                );
            }
            let _ = text_light;
        }
        crate::blocks::ArgType::Page => {
            let r = arg_field_rect(block, x, y, scale);
            gfx::rounded_rect(
                painter,
                view,
                r.min.x,
                r.min.y,
                r.width(),
                r.height(),
                6.0 * scale,
                Color32::from_rgb(242, 246, 248),
                Some((1.6 * scale, Color32::from_rgb(140, 40, 40))),
            );
            let inner = gfx::vrect(
                r.min.x + 3.0 * scale,
                r.min.y + 3.0 * scale,
                r.width() - 6.0 * scale,
                r.height() - 6.0 * scale,
            );
            gfx::rect(
                painter,
                view,
                inner.min.x,
                inner.min.y,
                inner.width(),
                inner.height(),
                Color32::from_rgb(78, 173, 218),
                None,
            );
            if palette {
                let label = block.arg.as_string();
                gfx::text(
                    painter,
                    view,
                    inner.center().x,
                    inner.center().y - 1.0 * scale,
                    Align2::CENTER_CENTER,
                    &label,
                    15.0 * scale,
                    text_light,
                    true,
                );
            } else {
                gfx::text(
                    painter,
                    view,
                    inner.center().x,
                    inner.center().y - 1.0 * scale,
                    Align2::CENTER_CENTER,
                    &format!("p.{}", block.arg.as_string()),
                    11.0 * scale,
                    text_light,
                    true,
                );
            }
        }
    }
    let _ = env;
}

fn truncate_for_width(
    painter: &Painter,
    view: View,
    text: &str,
    size_v: f32,
    bold: bool,
    max_w_v: f32,
) -> String {
    let fits = |s: &str| {
        painter
            .layout_no_wrap(
                s.to_string(),
                egui::FontId::new((size_v * view.scale).max(1.0), gfx::font_family(bold)),
                Color32::WHITE,
            )
            .size()
            .x
            / view.scale
            <= max_w_v
    };
    if fits(text) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 0 {
        let mut candidate: String = chars[..n].iter().collect();
        candidate.push('…');
        if fits(&candidate) {
            return candidate;
        }
        n -= 1;
    }
    "…".to_string()
}

/// Interactive argument region for workspace blocks in virtual canvas
/// coordinates (relative to `page` script canvas `(dx, dy)` plus workspace
/// origin at `SCRIPTS_Y`).
pub fn arg_field_rect(block: &Block, x: f32, y: f32, scale: f32) -> Rect {
    let (w, h) = repeat_extents(block);
    match block.kind.arg_type() {
        crate::blocks::ArgType::Number => {
            if block.kind == BlockKind::Repeat {
                gfx::vrect(
                    x + (w - 62.0) * scale,
                    y + (h - 11.0) * scale,
                    42.0 * scale,
                    24.0 * scale,
                )
            } else {
                gfx::vrect(
                    x + 10.0 * scale,
                    y + 55.0 * scale,
                    42.0 * scale,
                    24.0 * scale,
                )
            }
        }
        crate::blocks::ArgType::Text => gfx::vrect(
            x + 6.0 * scale,
            y + 55.0 * scale,
            68.0 * scale,
            24.0 * scale,
        ),
        crate::blocks::ArgType::SoundName => gfx::vrect(
            x + 4.0 * scale,
            y + 46.0 * scale,
            62.0 * scale,
            20.0 * scale,
        ),
        crate::blocks::ArgType::RecordedSound => gfx::vrect(
            x + 18.0 * scale,
            y + 38.0 * scale,
            32.0 * scale,
            32.0 * scale,
        ),
        crate::blocks::ArgType::MessageMenu => gfx::vrect(
            x + 15.0 * scale,
            y + 6.0 * scale,
            w * scale - 30.0 * scale,
            h * scale - 18.0 * scale,
        ),
        crate::blocks::ArgType::SpeedMenu => gfx::vrect(
            x + 18.0 * scale,
            y + 5.0 * scale,
            w * scale - 36.0 * scale,
            h * scale - 16.0 * scale,
        ),
        crate::blocks::ArgType::Page => gfx::vrect(
            x + 21.0 * scale,
            y + 12.0 * scale,
            44.0 * scale,
            36.0 * scale,
        ),
        crate::blocks::ArgType::None => gfx::vrect(x, y, w * scale, h * scale),
    }
}

// ---------------------------------------------------------------------------
// Tree helpers shared with the editor
// ---------------------------------------------------------------------------

pub fn find_block<'a>(script: &'a [Block], path: &[usize]) -> Option<&'a Block> {
    let (first, rest) = path.split_first()?;
    let b = script.get(*first)?;
    if rest.is_empty() {
        Some(b)
    } else {
        find_block(&b.inside, rest)
    }
}

pub fn find_block_mut<'a>(script: &'a mut [Block], path: &[usize]) -> Option<&'a mut Block> {
    let (first, rest) = path.split_first()?;
    let b = script.get_mut(*first)?;
    if rest.is_empty() {
        Some(b)
    } else {
        find_block_mut(&mut b.inside, rest)
    }
}

/// Remove `path` and all of its following siblings on that nesting level.
/// Returns the removed stack (first block first).
pub fn detach_stack(script: &mut Script, path: &[usize]) -> Option<Vec<Block>> {
    let (first, rest) = path.split_first()?;
    if rest.is_empty() {
        if *first >= script.len() {
            return None;
        }
        Some(script.split_off(*first))
    } else {
        let parent = script.get_mut(*first)?;
        detach_stack(&mut parent.inside, rest)
    }
}

/// Recursively shift every block in a stack by `(dx, dy)`.
pub fn shift_stack(stack: &mut [Block], dx: f32, dy: f32) {
    for b in stack {
        b.dx += dx;
        b.dy += dy;
        shift_stack(&mut b.inside, dx, dy);
    }
}

/// A block's outgoing (`flow` outie) dock in workspace coordinates.
///
/// Mirrors `Block.resolveDocks`: normal blocks use `(w - notch, h/2)`.
/// Repeat C-blocks use `(w - notch - 1, height - 33)` where `height` grows
/// with `vrubberband`.
fn out_dock_abs(b: &Block) -> (f32, f32) {
    let (w, h) = repeat_extents(b);
    if is_cblock_kind(b.kind) {
        (b.dx + w - NOTCH - 1.0, b.dy + h - 33.0)
    } else {
        (b.dx + w - NOTCH, b.dy + 33.0)
    }
}

/// A block's incoming (`flow` innie) dock relative to its top-left.
///
/// Normal blocks put it at mid-height (`y = 33`); a C-block places it on its
/// left arm at `height - 33`, which is why a repeat dropped after a normal
/// block sits 16 px above that block's top, not flush with it.
fn in_dock_rel_y(b: &Block) -> f32 {
    if is_cblock_kind(b.kind) {
        repeat_extents(b).1 - 33.0
    } else {
        33.0
    }
}

fn in_dock_abs(b: &Block) -> (f32, f32) {
    (b.dx, b.dy + in_dock_rel_y(b))
}

/// A repeat C-block's inside (`flow` outie) dock in workspace coordinates.
fn inside_dock_abs(rep: &Block) -> (f32, f32) {
    let (_, h) = repeat_extents(rep);
    (rep.dx + REPEAT_INSET_X, rep.dy + h - 33.0)
}

/// Top-left where `first` lands when aligned after `prev`'s outgoing dock.
fn target_after(prev: &Block, first: &Block) -> (f32, f32) {
    let (ox, oy) = out_dock_abs(prev);
    (ox, oy - in_dock_rel_y(first))
}

/// Top-left where `first` lands when aligned at a repeat's inside dock.
fn target_inside(rep: &Block, first: &Block) -> (f32, f32) {
    let (ox, oy) = inside_dock_abs(rep);
    (ox, oy - in_dock_rel_y(first))
}

fn shift_block(b: &mut Block, dx: f32, dy: f32) {
    b.dx += dx;
    b.dy += dy;
    shift_stack(&mut b.inside, dx, dy);
}

/// Recompute a repeat block's inside geometry so it matches the official
/// `Scripts.layoutCshape` / `layoutStrip` rules:
///
/// * nested C-blocks are normalised first so their `hrubberband` /
///   `vrubberband` extents (and therefore dock positions) are final,
/// * the inside chain is laid out horizontally from the C-block's inside dock,
/// * the C-block grows around that chain: the chain baseline stays put and
///   the C-block's top is moved up by any added height.  This is the
///   array-model equivalent of official `layoutCshape`, which calls
///   `moveBlock(b.left, b.top + (oldh - vrubberband) * scale)` after measuring
///   the children; it is what makes a dropped repeat visibly envelop its new
///   body instead of pushing the body down.
fn normalize_block_contents(b: &mut Block) {
    if !is_cblock_kind(b.kind) || b.inside.is_empty() {
        return;
    }
    // Nested C-blocks first: their heights determine this block's height.
    for c in b.inside.iter_mut() {
        normalize_block_contents(c);
    }

    // The first child's incoming dock is the anchor the C-block's inside dock
    // must keep meeting.  Capture it before moving the chain horizontally.
    let first_in_y = b.inside[0].dy + in_dock_rel_y(&b.inside[0]);

    // Put the first child at the C-block's inside x.
    let dx0 = b.dx + REPEAT_INSET_X - b.inside[0].dx;
    shift_stack(&mut b.inside, dx0, 0.0);

    // Chain subsequent children along their outgoing / incoming docks.
    let n = b.inside.len();
    for i in 0..n.saturating_sub(1) {
        let (tx, ty) = target_after(&b.inside[i], &b.inside[i + 1]);
        let dx = tx - b.inside[i + 1].dx;
        let dy = ty - b.inside[i + 1].dy;
        shift_block(&mut b.inside[i + 1], dx, dy);
    }

    // Redraw the C-block around its finished chain: its height is now final,
    // so place its top such that the inside dock still meets the anchor.
    let (_, h) = repeat_extents(b);
    b.dy = first_in_y - (h - 33.0);
}

/// Reflow one horizontal script strip (or a repeat body) in place, keeping
/// the first block's position and moving every following sibling to the next
/// dock.  This is the array-model equivalent of `Scripts.layoutStrip`.
pub fn normalize_sequence(seq: &mut [Block]) {
    for b in seq.iter_mut() {
        normalize_block_contents(b);
    }
    let n = seq.len();
    for i in 0..n.saturating_sub(1) {
        let (tx, ty) = target_after(&seq[i], &seq[i + 1]);
        let dx = tx - seq[i + 1].dx;
        let dy = ty - seq[i + 1].dy;
        shift_block(&mut seq[i + 1], dx, dy);
    }
}

/// Link `stack[0]` and its stack after `prev`, using the original dock rule,
/// and return the shift applied to the dragged stack.
pub fn snap_stack_after(prev: &Block, stack: &mut [Block]) -> (f32, f32) {
    let Some(first) = stack.first() else {
        return (0.0, 0.0);
    };
    let (tx, ty) = target_after(prev, first);
    let dx = tx - first.dx;
    let dy = ty - first.dy;
    shift_stack(stack, dx, dy);
    (dx, dy)
}

/// Link `stack[0]` into a repeat body: `prepend` attaches it at the C-block's
/// inside dock (the official `connectBlock(0, repeat, 1)` behavior); otherwise
/// it appends after the last child.  The caller reflows the script afterwards
/// so following siblings and outer rubber bands update too.
pub fn snap_stack_inside_repeat(
    rep: &Block,
    stack: &mut [Block],
    prepend: bool,
) -> (f32, f32) {
    let Some(first) = stack.first() else {
        return (0.0, 0.0);
    };
    let (tx, ty) = if !prepend {
        if let Some(last) = rep.inside.last() {
            target_after(last, first)
        } else {
            target_inside(rep, first)
        }
    } else {
        target_inside(rep, first)
    };
    let dx = tx - first.dx;
    let dy = ty - first.dy;
    shift_stack(stack, dx, dy);
    (dx, dy)
}

/// Enumerate blocks whose outgoing or inside dock can accept a new stack.
///
/// Official ScratchJr exposes an outgoing dock on *every* non-ending block,
/// not only on the tail of a strip.  Including non-tail blocks is what makes
/// inserting a dragged stack between two existing siblings possible: the
/// anchor is the block immediately before the insertion point, and the old
/// following siblings are reflowed to the right after the splice.
#[derive(Clone, Debug, PartialEq)]
pub enum DockCandidate {
    /// Insert immediately after the anchor block at `path`.
    After {
        script_idx: usize,
        path: Vec<usize>,
    },
    /// Insert at the front of a repeat body (repeat's inside dock).
    InsideRepeat {
        script_idx: usize,
        repeat_path: Vec<usize>,
    },
    /// Wrap the anchor and its following chain in a single empty repeat
    /// (official `snapCshape` placing at a block's incoming dock).
    WrapChain {
        script_idx: usize,
        path: Vec<usize>,
    },
    /// Place the stack before the first block of a top-level strip, using the
    /// stack tail's outgoing dock against that block's incoming dock
    /// (official `snapBlock` place-outie fallback).
    Before { script_idx: usize },
}

fn walk_sequence_docks(
    seq: &[Block],
    prefix: &mut Vec<usize>,
    script_idx: usize,
    out: &mut Vec<DockCandidate>,
) {
    for (i, b) in seq.iter().enumerate() {
        prefix.push(i);
        if !b.kind.is_start() && !b.kind.is_end() && !b.kind.is_caret() {
            // Official `available(1, me, drag)` matches the dragged empty
            // repeat's inside dock against every flow incoming dock, so an
            // empty repeat can envelop a block and the chain after it.
            out.push(DockCandidate::WrapChain {
                script_idx,
                path: prefix.clone(),
            });
        }
        if b.kind == BlockKind::Repeat {
            // The inside dock is always exposed, even when occupied; dropping
            // on it prepends to the body (official connectLast behavior).
            out.push(DockCandidate::InsideRepeat {
                script_idx,
                repeat_path: prefix.clone(),
            });
            if !b.inside.is_empty() {
                walk_sequence_docks(&b.inside, prefix, script_idx, out);
            }
            // Outgoing dock after the C-block, whether or not it is the tail.
            out.push(DockCandidate::After {
                script_idx,
                path: prefix.clone(),
            });
        } else if !b.kind.is_end() && !b.kind.is_caret() {
            // Outgoing dock on every non-ending block, including middle
            // siblings so a block can be inserted between two blocks.
            out.push(DockCandidate::After {
                script_idx,
                path: prefix.clone(),
            });
        }
        prefix.pop();
    }
}

/// All possible snap destinations for a stack in the current sprite's scripts.
pub fn dock_candidates(scripts: &[Script]) -> Vec<DockCandidate> {
    let mut out = Vec::new();
    for (si, strip) in scripts.iter().enumerate() {
        walk_sequence_docks(strip, &mut Vec::new(), si, &mut out);
        // Official `available` also matches the dragged stack tail's outgoing
        // dock to any flow incoming dock; for the first top-level block that
        // inserts the stack before the strip.  (First repeat-body children are
        // already covered by the repeat's InsideRepeat dock.)
        if let Some(first) = strip.first() {
            if !first.kind.is_start() && !first.kind.is_caret() {
                out.push(DockCandidate::Before { script_idx: si });
            }
        }
    }
    out
}

pub fn can_attach_after(prev: &Block, next: &Block) -> bool {
    !prev.kind.is_end() && !next.kind.is_start() && !next.kind.is_caret()
}

/// Whether `stack` is the single empty repeat that official `snapCshape`
/// handles: it may wrap an existing chain or adopt an occupied repeat body.
pub fn stack_wraps_chain(stack: &[Block]) -> bool {
    stack.len() == 1 && stack[0].kind == BlockKind::Repeat && stack[0].inside.is_empty()
}

/// Computed geometry of the grey repeat caret when an empty repeat would wrap
/// an existing chain.  `dx`/`dy` are the repeat's final top-left; `w`/`h` are
/// its final C-shape extents after `redrawRepeat` (`layoutCshape`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapPreview {
    pub dx: f32,
    pub dy: f32,
    pub w: f32,
    pub h: f32,
}

fn wrap_geometry_from_seq(seq: &[Block], anchor_idx: usize) -> Option<WrapPreview> {
    let tail = seq.get(anchor_idx..)?;
    let anchor = tail.first()?;
    if anchor.kind.is_start() || anchor.kind.is_end() || anchor.kind.is_caret() {
        return None;
    }
    // Official `connectBlock` hoists a trailing ending block out of the
    // repeat body (`inside.findLast().anEnd`), leaving it after the repeat.
    let wrapped_len = if tail.last().map(|b| b.kind.is_end()).unwrap_or(false) {
        if tail.len() <= 1 {
            return None;
        }
        tail.len() - 1
    } else {
        tail.len()
    };
    let wrapped = &tail[..wrapped_len];
    let first = wrapped.first()?;
    let last = wrapped.last()?;
    let chain_width = (last.dx + block_total_width(last) - first.dx).max(0.0);
    let max_child_h = wrapped
        .iter()
        .map(block_total_height)
        .fold(0.0f32, f32::max);
    let w = REPEAT_BASE_W + (chain_width - 76.0).max(0.0);
    let h = REPEAT_BASE_H + (max_child_h - 66.0).max(0.0);
    let anchor_in_y = anchor.dy + in_dock_rel_y(anchor);
    Some(WrapPreview {
        dx: anchor.dx - REPEAT_INSET_X,
        dy: anchor_in_y - (h - 33.0),
        w,
        h,
    })
}

fn sequence_and_index<'a>(
    scripts: &'a [Script],
    script_idx: usize,
    path: &[usize],
) -> Option<(&'a [Block], usize)> {
    let script = scripts.get(script_idx)?;
    if path.len() == 1 {
        return Some((script.as_slice(), *path.first()?));
    }
    let parent = find_block(script, &path[..path.len() - 1])?;
    Some((parent.inside.as_slice(), *path.last()?))
}

/// Geometry of the repeat-caret preview for a wrap candidate before it is
/// attached into its parent strip (used for snap proximity).
pub fn wrap_preview(
    scripts: &[Script],
    script_idx: usize,
    path: &[usize],
) -> Option<WrapPreview> {
    let (seq, idx) = sequence_and_index(scripts, script_idx, path)?;
    wrap_geometry_from_seq(seq, idx)
}

/// Simulate a wrap drop and return the final caret geometry plus a temporary
/// script tree with the placeholder repeat flattened back into its wrapped
/// body.  Used for the live drag preview so the chain visibly snaps inside
/// the repeat exactly where it will land on release, without drawing an
/// orange repeat block yet.
pub fn simulate_wrap_preview(
    scripts: &[Script],
    stack: &[Block],
    script_idx: usize,
    path: &[usize],
) -> Option<(WrapPreview, Vec<Script>)> {
    let mut out = scripts.to_vec();
    let (si, new_path) = apply_drop(
        &mut out,
        stack.to_vec(),
        0.0,
        0.0,
        Some(DockCandidate::WrapChain {
            script_idx,
            path: path.to_vec(),
        }),
    )?;
    let rep = find_block(&out[si], &new_path)?.clone();
    let geom = WrapPreview {
        dx: rep.dx,
        dy: rep.dy,
        w: repeat_extents(&rep).0,
        h: repeat_extents(&rep).1,
    };
    let script = out.get_mut(si)?;
    if new_path.len() == 1 {
        let idx = new_path[0];
        if idx >= script.len() {
            return None;
        }
        let rep = script.remove(idx);
        script.splice(idx..idx, rep.inside);
    } else {
        let prefix = &new_path[..new_path.len() - 1];
        let parent = find_block_mut(script, prefix)?;
        let idx = *new_path.last()?;
        if idx >= parent.inside.len() {
            return None;
        }
        let rep = parent.inside.remove(idx);
        parent.inside.splice(idx..idx, rep.inside);
    }
    Some((geom, out))
}

/// Build the temporary caret block that represents `stack` during a drag.
/// Mirrors official `Scripts.getCaretType`.
fn preview_caret_for_stack(stack: &[Block]) -> Option<Block> {
    let first = stack.first()?;
    if first.kind.is_start() {
        return Some(Block::new(BlockKind::CaretStart));
    }
    if stack.last().map(|b| b.kind.is_end()).unwrap_or(false) {
        return Some(Block::new(BlockKind::CaretEnd));
    }
    if stack.len() == 1 && is_cblock_kind(first.kind) {
        let mut c = Block::new(BlockKind::CaretRepeat);
        // A repeat dragged with an existing body keeps that body in the
        // preview silhouette; a single empty repeat starts empty and wraps.
        c.inside = first.inside.clone();
        return Some(c);
    }
    Some(Block::new(BlockKind::CaretCmd))
}

/// Simulate official `Scripts.insertCaret` + `layout(flowCaret)` for a dock:
/// insert the grey caret silhouette as a real temporary block into a cloned
/// script tree and reflow it.  This makes following siblings displace for
/// normal inserts, makes a repeat caret adopt/wrap the anchored chain, and
/// lets enclosing C-blocks grow around the previewed body exactly as they do
/// in the official app.  The returned tree is only rendered; it is never
/// saved or hit-tested.
pub fn simulate_caret_preview(
    scripts: &[Script],
    stack: &[Block],
    dock: &DockCandidate,
) -> Option<Vec<Script>> {
    if stack.is_empty() {
        return None;
    }
    let mut caret = preview_caret_for_stack(stack)?;
    let mut out = scripts.to_vec();
    match dock {
        DockCandidate::After {
            script_idx,
            path,
        } => {
            if path.is_empty() {
                return None;
            }
            let script = out.get_mut(*script_idx)?;
            let idx = *path.last()?;
            let parent_path = &path[..path.len() - 1];
            let seq: &mut Vec<Block> = if parent_path.is_empty() {
                &mut *script
            } else {
                &mut find_block_mut(script, parent_path)?.inside
            };
            let insert_at = (idx + 1).min(seq.len());
            let mut adopted = false;
            if stack_wraps_chain(stack) && caret.kind == BlockKind::CaretRepeat {
                // Official `connectLast` on a c-shape caret adopts the chain
                // that followed the target block; a trailing end is hoisted
                // back outside the C-block.
                let mut tail = seq.split_off(insert_at);
                let adopt = tail
                    .first()
                    .map(|b| !b.kind.is_end())
                    .unwrap_or(false);
                if adopt {
                    let trailing_end = if tail.len() > 1
                        && tail.last().map(|b| b.kind.is_end()).unwrap_or(false)
                    {
                        tail.pop()
                    } else {
                        None
                    };
                    caret.inside = tail;
                    seq.push(caret.clone());
                    if let Some(end) = trailing_end {
                        seq.push(end);
                    }
                    adopted = true;
                } else {
                    seq.extend(tail);
                }
            }
            if !adopted {
                seq.insert(insert_at, caret);
            }
            normalize_sequence(script);
        }
        DockCandidate::InsideRepeat {
            script_idx,
            repeat_path,
        } => {
            let script = out.get_mut(*script_idx)?;
            let rep = find_block_mut(script, repeat_path)?;
            if caret.kind == BlockKind::CaretRepeat
                && stack_wraps_chain(stack)
                && !rep.inside.is_empty()
            {
                // Official c-shape adoption: the inner repeat wraps the old
                // body, while the outer repeat grows around the nested C.
                let old = std::mem::take(&mut rep.inside);
                caret.inside = old;
                rep.inside.push(caret);
            } else {
                let (tx, ty) = target_inside(rep, &caret);
                caret.dx = tx;
                caret.dy = ty;
                rep.inside.insert(0, caret);
            }
            normalize_sequence(script);
        }
        DockCandidate::WrapChain { script_idx, path } => {
            if path.is_empty() {
                return None;
            }
            let (ax, ay, anchor_in_y) = {
                let (seq, idx) = sequence_and_index(&out, *script_idx, path)?;
                let anchor = seq.get(idx)?;
                (anchor.dx, anchor.dy, in_dock_rel_y(anchor))
            };
            // Trigger position uses the empty caretrepeat geometry; layout
            // then grows the C-block upward around nested bodies.
            caret.dx = ax - REPEAT_INSET_X;
            caret.dy = ay + anchor_in_y - (REPEAT_BASE_H - 33.0);
            let script = out.get_mut(*script_idx)?;
            let idx = *path.last()?;
            let parent_path = &path[..path.len() - 1];
            let seq: &mut Vec<Block> = if parent_path.is_empty() {
                &mut *script
            } else {
                &mut find_block_mut(script, parent_path)?.inside
            };
            if idx >= seq.len() {
                return None;
            }
            let mut tail = seq.split_off(idx);
            let trailing_end = if tail.len() > 1
                && tail.last().map(|b| b.kind.is_end()).unwrap_or(false)
            {
                tail.pop()
            } else {
                None
            };
            caret.inside = tail;
            seq.push(caret);
            if let Some(end) = trailing_end {
                seq.push(end);
            }
            normalize_sequence(script);
        }
        DockCandidate::Before { script_idx } => {
            let script = out.get_mut(*script_idx)?;
            let target = script.first()?.clone();
            let (w, h) = repeat_extents(&caret);
            let (tox, toy) = if is_cblock_kind(caret.kind) {
                (w - NOTCH - 1.0, h - 33.0)
            } else {
                (w - NOTCH, 33.0)
            };
            caret.dx = target.dx - tox;
            caret.dy = target.dy + in_dock_rel_y(&target) - toy;
            script.insert(0, caret);
            normalize_sequence(script);
        }
    }
    Some(out)
}

/// Whether a sibling follows `path` inside its own sequence.
fn has_following_sibling(scripts: &[Script], script_idx: usize, path: &[usize]) -> bool {
    let Some(script) = scripts.get(script_idx) else {
        return false;
    };
    if path.len() <= 1 {
        return path.first().map(|i| i + 1 < script.len()).unwrap_or(false);
    }
    let Some(parent) = find_block(script, &path[..path.len() - 1]) else {
        return false;
    };
    path.last()
        .map(|i| i + 1 < parent.inside.len())
        .unwrap_or(false)
}

/// Official `Scripts.isValid` checks for placing `stack` at a candidate dock.
fn dock_is_valid(scripts: &[Script], stack: &[Block], c: &DockCandidate) -> bool {
    let (Some(first), Some(last)) = (stack.first(), stack.last()) else {
        return false;
    };
    if first.kind.is_caret() {
        return false;
    }
    match c {
        DockCandidate::After {
            script_idx, path, ..
        } => {
            if first.kind.is_start() {
                // A start block owns a strip's head; it can only be prepended
                // before a headless strip via `Before`, never slot after a block.
                return false;
            }
            let Some(script) = scripts.get(*script_idx) else {
                return false;
            };
            let Some(prev) = find_block(script, path) else {
                return false;
            };
            if !can_attach_after(prev, first) {
                return false;
            }
            // A stack whose tail is an ending block may only terminate a
            // top-level strip; it can neither be inserted between two blocks
            // nor placed inside a repeat body.
            if last.kind.is_end()
                && (has_following_sibling(scripts, *script_idx, path) || path.len() > 1)
            {
                return false;
            }
            true
        }
        DockCandidate::InsideRepeat {
            script_idx,
            repeat_path,
        } => {
            if first.kind.is_start() {
                return false;
            }
            let Some(rep) = scripts
                .get(*script_idx)
                .and_then(|s| find_block(s, repeat_path))
            else {
                return false;
            };
            if rep.kind != BlockKind::Repeat {
                return false;
            }
            // Ending blocks never live inside a repeat body (official
            // `isValid` rejects `anEnd` into a repeat inside dock or inside
            // any C-shape chain).
            if last.kind.is_end() {
                return false;
            }
            true
        }
        DockCandidate::WrapChain { script_idx, path } => {
            if !stack_wraps_chain(stack) {
                return false;
            }
            let Some(script) = scripts.get(*script_idx) else {
                return false;
            };
            let Some(anchor) = find_block(script, path) else {
                return false;
            };
            if anchor.kind.is_start() || anchor.kind.is_end() || anchor.kind.is_caret() {
                return false;
            }
            let Some((seq, idx)) = sequence_and_index(scripts, *script_idx, path) else {
                return false;
            };
            wrap_geometry_from_seq(seq, idx).is_some()
        }
        DockCandidate::Before { script_idx } => {
            let Some(target) = scripts.get(*script_idx).and_then(|s| s.first()) else {
                return false;
            };
            if target.kind.is_start() || target.kind.is_caret() {
                return false;
            }
            if first.kind.is_caret() {
                return false;
            }
            // Ending blocks expose a `changestate` outgoing dock, not `flow`,
            // so they cannot be placed before another block.
            !last.kind.is_end() && !last.kind.is_caret()
        }
    }
}

/// Compute where `stack[0]`'s top-left must land for a dock candidate.
pub fn dock_target(
    scripts: &[Script],
    dock: &DockCandidate,
    stack: &[Block],
) -> Option<(f32, f32)> {
    let first = stack.first()?;
    match dock {
        DockCandidate::After {
            script_idx, path, ..
        } => {
            let prev = scripts
                .get(*script_idx)
                .and_then(|s| find_block(s, path))?;
            Some(target_after(prev, first))
        }
        DockCandidate::InsideRepeat {
            script_idx,
            repeat_path,
        } => {
            let rep = scripts
                .get(*script_idx)
                .and_then(|s| find_block(s, repeat_path))?;
            if rep.kind != BlockKind::Repeat {
                return None;
            }
            Some(target_inside(rep, first))
        }
        DockCandidate::WrapChain { script_idx, path } => {
            let anchor = scripts
                .get(*script_idx)
                .and_then(|s| find_block(s, path))?;
            // Official `available(1, me)` aligns the empty caret repeat's
            // inside dock (35, 82 - 33) with the anchor's incoming flow dock.
            Some((
                anchor.dx - REPEAT_INSET_X,
                anchor.dy + in_dock_rel_y(anchor) - (REPEAT_BASE_H - 33.0),
            ))
        }
        DockCandidate::Before { script_idx } => {
            let target = scripts.get(*script_idx)?.first()?;
            let last = stack.last()?;
            let (tox, toy) = out_dock_abs(last);
            let (tix, tiy) = in_dock_abs(target);
            let dx = tix - tox;
            let dy = tiy - toy;
            Some((first.dx + dx, first.dy + dy))
        }
    }
}

/// Does `scripts` contain this exact path (guarding against stale drags)?
pub fn path_exists(scripts: &[Script], script_idx: usize, path: &[usize]) -> bool {
    scripts
        .get(script_idx)
        .and_then(|s| find_block(s, path))
        .is_some()
}

/// Hit-test workspace blocks. `origin_y` is `SCRIPTS_Y` (virtual canvas y of
/// `dy = 0`). Returns the top-most matching `(script_idx, path)`.
pub fn hit_workspace_block(scripts: &[Script], pos: Pos2) -> Option<(usize, Vec<usize>)> {
    let mut found: Option<(usize, Vec<usize>)> = None;
    for (si, strip) in scripts.iter().enumerate() {
        walk_hit(strip, &mut Vec::new(), si, pos, &mut found);
    }
    found
}

fn walk_hit(
    seq: &[Block],
    prefix: &mut Vec<usize>,
    script_idx: usize,
    pos: Pos2,
    found: &mut Option<(usize, Vec<usize>)>,
) {
    for (i, b) in seq.iter().enumerate() {
        prefix.push(i);
        let (w, h) = repeat_extents(b);
        let r = gfx::vrect(b.dx, SCRIPTS_Y + b.dy, w, h + 12.0);
        if r.contains(pos) {
            // Prefer a nested block if the pointer is also inside it (repeat
            // body blocks are drawn on top of the C-shape).
            *found = Some((script_idx, prefix.clone()));
            if b.kind == BlockKind::Repeat && !b.inside.is_empty() {
                walk_hit(&b.inside, prefix, script_idx, pos, found);
            }
        }
        prefix.pop();
    }
}

/// Pick the nearest snap dock for a dragged stack whose first block is at
/// `(drag_x, drag_y)`.  `max_dist` is in virtual pixels measured between the
/// dragged first block's current position and the dock target position.
pub fn nearest_dock(
    scripts: &[Script],
    stack: &[Block],
    drag_x: f32,
    drag_y: f32,
    max_dist: f32,
) -> Option<DockCandidate> {
    stack.first()?;
    let mut best: Option<(f32, DockCandidate)> = None;
    for c in dock_candidates(scripts) {
        if !dock_is_valid(scripts, stack, &c) {
            continue;
        }
        let Some((px, py)) = dock_target(scripts, &c, stack) else {
            continue;
        };
        let dist = ((px - drag_x).powi(2) + (py - drag_y).powi(2)).sqrt();
        if dist <= max_dist
            && best
                .as_ref()
                .map(|(d, _)| dist < *d)
                .unwrap_or(true)
        {
            best = Some((dist, c));
        }
    }
    best.map(|(_, c)| c)
}

/// Insert a dragged stack at the chosen dock, or as a new top-level script.
/// Returns the path where the first block ended up (for selecting/continuing).
///
/// Insertion happens **in place** in the sibling sequence, and the whole
/// affected script is then reflowed (`normalize_sequence`) so existing blocks
/// after the insertion point, enclosing repeat extents, and outer siblings
/// all shift to their official dock positions.
pub fn apply_drop(
    scripts: &mut Vec<Script>,
    stack: Vec<Block>,
    drop_x: f32,
    drop_y: f32,
    dock: Option<DockCandidate>,
) -> Option<(usize, Vec<usize>)> {
    if stack.is_empty() {
        return None;
    }
    match dock {
        Some(DockCandidate::After {
            script_idx, path, ..
        }) => {
            if path.is_empty() {
                return None;
            }
            let script = scripts.get_mut(script_idx)?;
            let prev = find_block(script, &path)?.clone();
            let mut stack = stack;
            // Align the dragged stack's own internal chain (including nested
            // repeat bodies) before computing its dock target.
            normalize_sequence(&mut stack);
            snap_stack_after(&prev, &mut stack);
            let insert_at = (*path.last()? + 1).min(
                if path.len() == 1 {
                    script.len()
                } else {
                    find_block(script, &path[..path.len() - 1])?.inside.len()
                },
            );
            let parent_path = &path[..path.len() - 1];
            let seq: &mut Vec<Block> = if parent_path.is_empty() {
                &mut *script
            } else {
                &mut find_block_mut(script, parent_path)?.inside
            };
            let mut adopted = false;
            if stack_wraps_chain(&stack) {
                // Official `connectLast` for a c-shape placed after a block:
                // adopt the following chain into the repeat body, hoisting a
                // trailing ending block outside the C-block.
                let mut tail = seq.split_off(insert_at);
                let adopt = tail
                    .first()
                    .map(|b| !b.kind.is_end())
                    .unwrap_or(false);
                if adopt {
                    let trailing_end = if tail.len() > 1
                        && tail.last().map(|b| b.kind.is_end()).unwrap_or(false)
                    {
                        tail.pop()
                    } else {
                        None
                    };
                    stack[0].inside = tail;
                    seq.extend(stack.drain(..));
                    if let Some(end) = trailing_end {
                        seq.push(end);
                    }
                    adopted = true;
                } else {
                    seq.extend(tail);
                }
            }
            let new_path = if !adopted {
                if parent_path.is_empty() {
                    script.splice(insert_at..insert_at, stack);
                } else {
                    find_block_mut(script, parent_path)?
                        .inside
                        .splice(insert_at..insert_at, stack);
                }
                let mut p = parent_path.to_vec();
                p.push(insert_at);
                p
            } else {
                let mut p = parent_path.to_vec();
                p.push(insert_at);
                p
            };
            // Reflow every sibling after the insertion point and update
            // enclosing repeat rubber bands.
            normalize_sequence(script);
            Some((script_idx, new_path))
        }
        Some(DockCandidate::InsideRepeat {
            script_idx,
            repeat_path,
        }) => {
            let script = scripts.get_mut(script_idx)?;
            let rep_geom = find_block(script, &repeat_path)?.clone();
            let mut stack = stack;
            normalize_sequence(&mut stack);
            snap_stack_inside_repeat(&rep_geom, &mut stack, true);
            let insert_at = 0usize;
            let rep = find_block_mut(script, &repeat_path)?;
            if stack_wraps_chain(&stack) && !rep.inside.is_empty() {
                // Official `connectLast`: an empty repeat dropped on another
                // repeat's inside dock adopts that repeat's existing body, so
                // the new C-block visually envelopes it as a nested loop.
                let old_inside = std::mem::take(&mut rep.inside);
                stack[0].inside = old_inside;
            }
            rep.inside.splice(insert_at..insert_at, stack);
            normalize_sequence(script);
            let mut p = repeat_path;
            p.push(insert_at);
            Some((script_idx, p))
        }
        Some(DockCandidate::WrapChain { script_idx, path }) => {
            if path.is_empty() {
                return None;
            }
            let geom = wrap_preview(scripts, script_idx, &path)?;
            let anchor_idx = *path.last()?;
            let parent_path = &path[..path.len() - 1];
            let script = scripts.get_mut(script_idx)?;
            let seq: &mut Vec<Block> = if parent_path.is_empty() {
                &mut *script
            } else {
                &mut find_block_mut(script, parent_path)?.inside
            };
            if anchor_idx >= seq.len() {
                return None;
            }
            let mut tail = seq.split_off(anchor_idx);
            // Official `connectBlock` hoists a trailing ending block out of
            // the repeat body and places it after the repeat.
            let trailing_end = if tail.len() > 1
                && tail.last().map(|b| b.kind.is_end()).unwrap_or(false)
            {
                tail.pop()
            } else {
                None
            };
            let mut rep = Block::new(BlockKind::Repeat);
            rep.dx = geom.dx;
            rep.dy = geom.dy;
            rep.inside = tail;
            seq.push(rep);
            if let Some(end) = trailing_end {
                seq.push(end);
            }
            normalize_sequence(script);
            let mut new_path = parent_path.to_vec();
            new_path.push(anchor_idx);
            Some((script_idx, new_path))
        }
        Some(DockCandidate::Before { script_idx }) => {
            let script = scripts.get_mut(script_idx)?;
            if script.is_empty() {
                return None;
            }
            let mut stack = stack;
            normalize_sequence(&mut stack);
            let last = stack.last()?;
            let target = script.first()?;
            let (tox, toy) = out_dock_abs(last);
            let (tix, tiy) = in_dock_abs(target);
            shift_stack(&mut stack, tix - tox, tiy - toy);
            script.splice(0..0, stack);
            normalize_sequence(script);
            Some((script_idx, vec![0]))
        }
        None => {
            let mut stack = stack;
            normalize_sequence(&mut stack);
            let first = &mut stack[0];
            let dx = (drop_x - first.dx).clamp(-first.dx + 4.0, 1024.0 - first.dx - 40.0);
            let dy = (drop_y - first.dy).clamp(4.0 - first.dy, 220.0);
            shift_stack(&mut stack, dx, dy);
            scripts.push(stack);
            Some((scripts.len() - 1, vec![0]))
        }
    }
}

/// Remove a block and its following siblings at the path (right-click delete).
pub fn delete_stack_at(
    scripts: &mut Vec<Script>,
    script_idx: usize,
    path: &[usize],
) -> Option<Vec<Block>> {
    let script = scripts.get_mut(script_idx)?;
    let removed = detach_stack(script, path)?;
    if script.is_empty() {
        scripts.remove(script_idx);
    }
    Some(removed)
}

/// Convenience accessor matching the original `Block.findLast`.
pub fn find_last(b: &Block) -> &Block {
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: BlockKind, dx: f32, dy: f32) -> Block {
        let mut b = Block::new(kind);
        b.dx = dx;
        b.dy = dy;
        b
    }

    fn kinds(seq: &[Block]) -> Vec<BlockKind> {
        seq.iter().map(|b| b.kind).collect()
    }

    #[test]
    fn non_tail_blocks_expose_outgoing_docks() {
        let mut scripts = vec![vec![
            block(BlockKind::OnFlag, 40.0, 40.0),
            block(BlockKind::Forward, 113.0, 40.0),
            block(BlockKind::Hop, 178.0, 40.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let cands = dock_candidates(&scripts);
        assert!(cands.iter().any(|c| matches!(
            c,
            DockCandidate::After { script_idx: 0, path } if path == &vec![0]
        )));
        assert!(cands.iter().any(|c| matches!(
            c,
            DockCandidate::After { script_idx: 0, path } if path == &vec![1]
        )));
    }

    #[test]
    fn insert_between_existing_top_level_blocks_reflows_following() {
        let mut scripts = vec![vec![
            block(BlockKind::OnFlag, 40.0, 40.0),
            block(BlockKind::Forward, 113.0, 40.0),
            block(BlockKind::Hop, 178.0, 40.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let dock = DockCandidate::After {
            script_idx: 0,
            path: vec![0],
        };
        // Drop point far away: docking must place it precisely at the
        // OnFlag -> Forward joint, not at the strip tail.
        let (_, new_path) =
            apply_drop(&mut scripts, vec![block(BlockKind::Back, 800.0, 180.0)], 0.0, 0.0, Some(dock))
                .unwrap();
        assert_eq!(new_path, vec![1]);
        assert_eq!(
            kinds(&scripts[0]),
            vec![
                BlockKind::OnFlag,
                BlockKind::Back,
                BlockKind::Forward,
                BlockKind::Hop
            ]
        );
        // OnFlag 84, commands 76, overlapping notch 11: x = 40, 113, 178, 243.
        let xs: Vec<f32> = scripts[0].iter().map(|b| b.dx).collect();
        assert_eq!(xs, vec![40.0, 113.0, 178.0, 243.0]);
        assert!(scripts[0].iter().all(|b| (b.dy - 40.0).abs() < 0.01));
    }

    #[test]
    fn repeat_after_normal_block_uses_c_block_dock_height() {
        let mut scripts = [vec![
            block(BlockKind::OnClick, 40.0, 40.0),
            block(BlockKind::Repeat, 800.0, 180.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let click = &scripts[0][0];
        let repeat = &scripts[0][1];
        assert!((repeat.dx - (click.dx + 84.0 - NOTCH)).abs() < 0.01);
        // Repeat's incoming dock is at y = 82 - 33 = 49, while the normal
        // block's outgoing dock is at y = 33, so the C-block top sits 16 px
        // above the normal block's top.
        assert!((repeat.dy - (click.dy - 16.0)).abs() < 0.01);
        assert!((repeat.dy - 24.0).abs() < 0.01);
    }

    #[test]
    fn insert_between_repeat_body_blocks_expands_c_block_and_shifts_sibling() {
        let mut rep = block(BlockKind::Repeat, 40.0, 40.0);
        rep.inside.push(block(BlockKind::Forward, 75.0, 56.0));
        rep.inside.push(block(BlockKind::Hop, 140.0, 56.0));
        let mut scripts = vec![vec![rep, block(BlockKind::Forward, 220.0, 40.0)]];
        normalize_sequence(&mut scripts[0]);
        // Sanity: the repeat body sits 16 px below the C top and its tail sits
        // at the C-block's outgoing dock.
        assert_eq!(scripts[0][0].inside[0].dx, 75.0);
        assert_eq!(scripts[0][0].inside[1].dx, 140.0);
        assert_eq!(scripts[0][0].inside[0].dy, 56.0);
        assert_eq!(scripts[0][1].dx, 269.0);
        assert_eq!(scripts[0][1].dy, 56.0);

        let dock = DockCandidate::After {
            script_idx: 0,
            path: vec![0, 0],
        };
        apply_drop(
            &mut scripts,
            vec![block(BlockKind::Back, 800.0, 180.0)],
            0.0,
            0.0,
            Some(dock),
        )
        .unwrap();
        assert_eq!(
            kinds(&scripts[0][0].inside),
            vec![BlockKind::Forward, BlockKind::Back, BlockKind::Hop]
        );
        let xs: Vec<f32> = scripts[0][0].inside.iter().map(|b| b.dx).collect();
        assert_eq!(xs, vec![75.0, 140.0, 205.0]);
        assert!(scripts[0][0]
            .inside
            .iter()
            .all(|b| (b.dy - 56.0).abs() < 0.01));
        // h-rubberband = 76 + (205 - 75) - 76 = 130, so repeat width is 306.
        assert!((repeat_extents(&scripts[0][0]).0 - 306.0).abs() < 0.01);
        // The top-level sibling after the repeat reflows to the wider C-block.
        assert!((scripts[0][1].dx - (40.0 + 306.0 - NOTCH - 1.0)).abs() < 0.01);
        assert!((scripts[0][1].dx - 334.0).abs() < 0.01);
    }

    #[test]
    fn nested_repeat_stacks_top_caps_and_keeps_body_baseline() {
        let mut outer = block(BlockKind::Repeat, 40.0, 40.0);
        let mut inner = block(BlockKind::Repeat, 75.0, 40.0);
        inner.inside.push(block(BlockKind::Forward, 110.0, 56.0));
        outer.inside.push(inner);
        let mut scripts = [vec![block(BlockKind::OnClick, 40.0, 40.0), outer]];
        normalize_sequence(&mut scripts[0]);
        let click = &scripts[0][0];
        let outer = &scripts[0][1];
        let inner = &outer.inside[0];
        let body = &inner.inside[0];
        // Outer repeat contains a nested repeat (height 82), so its own
        // v-rubberband grows to 16 (height 98).  Its incoming dock at y =
        // h - 33 = 65 aligns with OnClick's outgoing dock at y = 73, putting
        // its top 32 px above the baseline; the inner repeat top is at 24,
        // and ordinary body blocks stay on the OnClick top baseline (40).
        assert!((outer.dy - 8.0).abs() < 0.01);
        assert!((inner.dy - 24.0).abs() < 0.01);
        assert!((body.dy - click.dy).abs() < 0.01);
        assert_eq!(inner.dx, outer.dx + REPEAT_INSET_X);
        assert_eq!(body.dx, inner.dx + REPEAT_INSET_X);
        assert!((repeat_extents(outer).1 - 98.0).abs() < 0.01);
        assert!((repeat_extents(inner).1 - 82.0).abs() < 0.01);
    }

    #[test]
    fn ending_stack_cannot_be_inserted_between_blocks_or_inside_repeat() {
        let mut scripts = vec![vec![
            block(BlockKind::OnFlag, 40.0, 40.0),
            block(BlockKind::Forward, 113.0, 40.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let mut ending = block(BlockKind::EndStack, 800.0, 180.0);
        ending.dx = 800.0;
        // Far from any dock: nearest_dock must not return the between-blocks
        // joint at path [0] for an ending stack.
        let stack = vec![ending];
        let d = nearest_dock(&scripts, &stack, 113.0, 40.0, 54.0);
        assert!(
            d.is_none(),
            "ending stack should not dock between existing blocks: {d:?}"
        );
    }

    #[test]
    fn empty_repeat_dropped_over_chain_wraps_start_and_tail() {
        let mut scripts = vec![vec![
            block(BlockKind::OnClick, 40.0, 40.0),
            block(BlockKind::Forward, 300.0, 180.0),
            block(BlockKind::Hop, 600.0, 180.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        // Wrap the chain beginning at Forward (top-level path [1]).
        let wrap = wrap_preview(&scripts, 0, &[1]).unwrap();
        // chain width = (Hop.right 254) - Forward.left 113 = 141;
        // C width = 176 + (141 - 76) = 241, height 82.
        assert_eq!((wrap.w, wrap.h), (241.0, 82.0));
        assert_eq!(wrap.dx, 113.0 - 35.0);
        assert_eq!(wrap.dy, 40.0 - 16.0);
        let stack = vec![block(BlockKind::Repeat, wrap.dx, wrap.dy)];
        let dock = nearest_dock(&scripts, &stack, wrap.dx, wrap.dy, 54.0);
        assert!(
            matches!(&dock, Some(DockCandidate::WrapChain { script_idx: 0, path }) if path == &vec![1]),
            "empty repeat over Forward should preview wrapping: {dock:?}"
        );
        let (_, new_path) =
            apply_drop(&mut scripts, stack, wrap.dx, wrap.dy, dock).unwrap();
        assert_eq!(new_path, vec![1]);
        assert_eq!(
            kinds(&scripts[0]),
            vec![BlockKind::OnClick, BlockKind::Repeat]
        );
        let rep = &scripts[0][1];
        assert_eq!(
            kinds(&rep.inside),
            vec![BlockKind::Forward, BlockKind::Hop]
        );
        // Repeat attaches after OnClick, so its left arm starts at 113 and
        // the wrapped chain indents 35 px into the C-block (official layout).
        assert_eq!(rep.dx, 113.0);
        assert_eq!(rep.dy, 24.0);
        assert_eq!(rep.inside[0].dx, 148.0);
        assert_eq!(rep.inside[1].dx, 213.0);
        assert!(rep.inside.iter().all(|b| (b.dy - 40.0).abs() < 0.01));
        assert_eq!(repeat_extents(rep), (241.0, 82.0));
    }

    #[test]
    fn repeat_wrap_hoists_trailing_ending_block_outside() {
        let mut scripts = vec![vec![
            block(BlockKind::OnClick, 40.0, 40.0),
            block(BlockKind::Forward, 300.0, 180.0),
            block(BlockKind::Hop, 600.0, 180.0),
            block(BlockKind::EndStack, 900.0, 180.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let wrap = wrap_preview(&scripts, 0, &[1]).unwrap();
        // Only Forward + Hop are enclosed; EndStack is hoisted after the C.
        assert_eq!((wrap.w, wrap.h), (241.0, 82.0));
        let stack = vec![block(BlockKind::Repeat, wrap.dx, wrap.dy)];
        let dock = Some(DockCandidate::WrapChain {
            script_idx: 0,
            path: vec![1],
        });
        apply_drop(&mut scripts, stack, wrap.dx, wrap.dy, dock).unwrap();
        assert_eq!(
            kinds(&scripts[0]),
            vec![
                BlockKind::OnClick,
                BlockKind::Repeat,
                BlockKind::EndStack
            ]
        );
        assert_eq!(
            kinds(&scripts[0][1].inside),
            vec![BlockKind::Forward, BlockKind::Hop]
        );
        let rep = &scripts[0][1];
        let end = &scripts[0][2];
        assert!((end.dx - (rep.dx + 241.0 - NOTCH - 1.0)).abs() < 0.01);
        assert!((end.dy - 40.0).abs() < 0.01);
    }

    #[test]
    fn empty_repeat_onto_occupied_repeat_body_adopts_and_nests_body() {
        let mut rep = block(BlockKind::Repeat, 900.0, 180.0);
        rep.inside.push(block(BlockKind::Forward, 130.0, 40.0));
        rep.inside.push(block(BlockKind::Hop, 195.0, 40.0));
        let mut scripts = vec![vec![block(BlockKind::OnClick, 40.0, 40.0), rep]];
        normalize_sequence(&mut scripts[0]);
        // OnClick -> Repeat(113,24), body Forward(148,40), Hop(213,40).
        assert_eq!(scripts[0][1].dx, 113.0);
        assert_eq!(scripts[0][1].dy, 24.0);
        assert_eq!(scripts[0][1].inside[0].dx, 148.0);
        assert_eq!(scripts[0][1].inside[1].dx, 213.0);

        let dock = DockCandidate::InsideRepeat {
            script_idx: 0,
            repeat_path: vec![1],
        };
        apply_drop(
            &mut scripts,
            vec![block(BlockKind::Repeat, 700.0, 500.0)],
            0.0,
            0.0,
            Some(dock),
        )
        .unwrap();
        let outer = &scripts[0][1];
        assert_eq!(kinds(&outer.inside), vec![BlockKind::Repeat]);
        let inner = &outer.inside[0];
        assert_eq!(
            kinds(&inner.inside),
            vec![BlockKind::Forward, BlockKind::Hop]
        );
        // Outer grows upward around the adopted body: outer top 8, inner 24,
        // original body baseline stays 40, indented 35 px under the inner C.
        assert_eq!(outer.dy, 8.0);
        assert_eq!(inner.dy, 24.0);
        assert_eq!(inner.dx, 148.0);
        assert_eq!(inner.inside[0].dx, 183.0);
        assert_eq!(inner.inside[1].dx, 248.0);
        assert!(inner.inside.iter().all(|b| (b.dy - 40.0).abs() < 0.01));
        assert_eq!(repeat_extents(outer), (341.0, 98.0));
    }

    #[test]
    fn empty_repeat_left_of_chain_attaches_before_first_block() {
        let mut scripts = vec![vec![
            block(BlockKind::Forward, 113.0, 40.0),
            block(BlockKind::Hop, 178.0, 40.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        // Before target: repeat outgoing dock (164,49) aligns with Forward's
        // incoming dock (113,73) -> repeat top-left (-51, 24).
        let stack = vec![block(BlockKind::Repeat, -51.0, 24.0)];
        let dock = nearest_dock(&scripts, &stack, -51.0, 24.0, 54.0);
        assert!(
            matches!(dock, Some(DockCandidate::Before { script_idx: 0 })),
            "repeat left of a headless command strip should attach before it: {dock:?}"
        );
        apply_drop(&mut scripts, stack, -51.0, 24.0, dock).unwrap();
        assert_eq!(
            kinds(&scripts[0]),
            vec![
                BlockKind::Repeat,
                BlockKind::Forward,
                BlockKind::Hop
            ]
        );
        let rep = &scripts[0][0];
        assert_eq!((rep.dx, rep.dy), (-51.0, 24.0));
        // Forward stays at the repeat's outgoing dock: -51 + 176 - 12 = 113.
        assert_eq!(scripts[0][1].dx, 113.0);
        assert_eq!(scripts[0][1].dy, 40.0);
    }

    #[test]
    fn start_stack_prepends_before_headless_strip() {
        let mut scripts = vec![vec![
            block(BlockKind::Forward, 113.0, 40.0),
            block(BlockKind::Hop, 178.0, 40.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        // Dragging an OnClick stack so its outgoing dock (73,33) meets the
        // headless strip's incoming dock at (113,73).
        let stack = vec![block(BlockKind::OnClick, 40.0, 40.0)];
        let dock = nearest_dock(&scripts, &stack, 40.0, 40.0, 54.0);
        assert!(
            matches!(dock, Some(DockCandidate::Before { script_idx: 0 })),
            "start block left of a headless strip should prepend: {dock:?}"
        );
        apply_drop(&mut scripts, stack, 40.0, 40.0, dock).unwrap();
        assert_eq!(
            kinds(&scripts[0]),
            vec![BlockKind::OnClick, BlockKind::Forward, BlockKind::Hop]
        );
        assert_eq!((scripts[0][0].dx, scripts[0][0].dy), (40.0, 40.0));
        // OnClick out dock = 40 + (84 - 11) = 113.
        assert_eq!(scripts[0][1].dx, 113.0);
        assert_eq!(scripts[0][1].dy, 40.0);
    }

    #[test]
    fn start_stack_cannot_attach_after_a_block() {
        let mut scripts = vec![vec![block(BlockKind::Hop, 40.0, 40.0)]];
        normalize_sequence(&mut scripts[0]);
        let stack = vec![block(BlockKind::OnClick, 20.0, 5.0)];
        assert!(!dock_is_valid(
            &scripts,
            &stack,
            &DockCandidate::After {
                script_idx: 0,
                path: vec![0],
            }
        ));
    }

    #[test]
    fn empty_repeat_wraps_tail_inside_existing_repeat_body() {
        let mut scripts = vec![vec![
            block(BlockKind::OnClick, 40.0, 40.0),
            Block::new(BlockKind::Repeat),
        ]];
        scripts[0][1].dx = 113.0;
        scripts[0][1].dy = 24.0;
        scripts[0][1].inside = vec![
            block(BlockKind::Forward, 0.0, 0.0),
            block(BlockKind::Hop, 0.0, 0.0),
        ];
        normalize_sequence(&mut scripts[0]);
        let outer_dy = scripts[0][1].dy;
        let fwd = &scripts[0][1].inside[0];
        let (sx, sy) = (fwd.dx, fwd.dy);
        let hop = &scripts[0][1].inside[1];
        assert_eq!((hop.dx, hop.dy), (sx + 65.0, sy));
        // The first body block's wrap target coincides with the outer repeat's
        // slot after OnClick, so official snapCshape prioritizes After there.
        // Wrapping the tail Hop is unambiguous: its wrap target is 35 px left.
        let stack = vec![block(BlockKind::Repeat, sx + 30.0, sy - 16.0)];
        let dock = nearest_dock(&scripts, &stack, sx + 30.0, sy - 16.0, 54.0);
        assert!(
            matches!(
                dock,
                Some(DockCandidate::WrapChain { script_idx: 0, ref path }) if path == &vec![1, 1]
            ),
            "empty repeat over tail body block should wrap that chain: {dock:?}"
        );
        apply_drop(&mut scripts, stack, sx + 30.0, sy - 16.0, dock).unwrap();
        let outer = &scripts[0][1];
        assert_eq!(outer.kind, BlockKind::Repeat);
        assert_eq!(outer.inside.len(), 2);
        assert_eq!(outer.inside[0].kind, BlockKind::Forward);
        let inner = &outer.inside[1];
        assert_eq!(inner.kind, BlockKind::Repeat);
        assert_eq!(kinds(&inner.inside), vec![BlockKind::Hop]);
        // The new repeat takes Hop's old body slot and grows upward; Hop
        // indents 35 px but keeps its body baseline.
        assert_eq!((inner.dx, inner.dy), (sx + 65.0, sy - 16.0));
        assert_eq!(
            (inner.inside[0].dx, inner.inside[0].dy),
            (sx + 100.0, sy)
        );
        assert_eq!((outer.inside[0].dx, outer.inside[0].dy), (sx, sy));
        // Outer expands upward to contain the nested C-block.
        assert_eq!(outer.dy, outer_dy - 16.0);
        assert_eq!(repeat_extents(outer).1, 98.0);
    }

    #[test]
    fn repeat_growth_moves_c_block_top_up_not_body_down() {
        let mut outer = block(BlockKind::Repeat, 40.0, 40.0);
        let mut inner = block(BlockKind::Repeat, 75.0, 40.0);
        inner.inside.push(block(BlockKind::Forward, 110.0, 56.0));
        outer.inside.push(inner);
        let mut seq = [outer];
        normalize_sequence(&mut seq);
        // C-block grows from 82 to 98 for the nested repeat; its top moves
        // up 16 px while the ordinary body block keeps its 56 baseline.
        assert_eq!(seq[0].dy, 24.0);
        assert_eq!(seq[0].inside[0].dy, 40.0);
        assert_eq!(seq[0].inside[0].inside[0].dy, 56.0);
        assert_eq!(repeat_extents(&seq[0]).1, 98.0);
    }
    #[test]
    fn caret_preview_reflows_following_blocks_for_normal_insert() {
        let mut scripts = vec![vec![
            block(BlockKind::OnFlag, 40.0, 40.0),
            block(BlockKind::Forward, 200.0, 180.0),
            block(BlockKind::Hop, 400.0, 180.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let dock = DockCandidate::After {
            script_idx: 0,
            path: vec![0],
        };
        let stack = vec![block(BlockKind::Back, 800.0, 180.0)];
        let preview = simulate_caret_preview(&scripts, &stack, &dock).unwrap();
        assert_eq!(
            kinds(&preview[0]),
            vec![
                BlockKind::OnFlag,
                BlockKind::CaretCmd,
                BlockKind::Forward,
                BlockKind::Hop
            ]
        );
        // OnFlag occupies 40..124 with out dock at 113; the caret takes the
        // slot at 113 and pushes Forward/Hop 65 px right.
        assert_eq!(preview[0][0].dx, 40.0);
        assert_eq!(preview[0][1].dx, 113.0);
        assert_eq!(preview[0][2].dx, 178.0);
        assert_eq!(preview[0][3].dx, 243.0);
        // The source scripts remain untouched by the preview.
        assert_eq!(scripts[0][1].dx, 113.0);
    }

    #[test]
    fn empty_repeat_after_previous_wraps_chain_in_preview_and_drop() {
        let mut scripts = vec![vec![
            block(BlockKind::OnClick, 40.0, 40.0),
            block(BlockKind::Forward, 300.0, 180.0),
            block(BlockKind::Hop, 600.0, 180.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let dock = DockCandidate::After {
            script_idx: 0,
            path: vec![0],
        };
        let stack = vec![block(BlockKind::Repeat, 113.0, 24.0)];
        let preview = simulate_caret_preview(&scripts, &stack, &dock).unwrap();
        assert_eq!(
            kinds(&preview[0]),
            vec![BlockKind::OnClick, BlockKind::CaretRepeat]
        );
        let caret = &preview[0][1];
        assert_eq!((caret.dx, caret.dy), (113.0, 24.0));
        assert_eq!(
            kinds(&caret.inside),
            vec![BlockKind::Forward, BlockKind::Hop]
        );
        assert_eq!((caret.inside[0].dx, caret.inside[0].dy), (148.0, 40.0));
        assert_eq!((caret.inside[1].dx, caret.inside[1].dy), (213.0, 40.0));
        assert_eq!(repeat_extents(caret), (241.0, 82.0));

        apply_drop(&mut scripts, stack, 0.0, 0.0, Some(dock)).unwrap();
        assert_eq!(
            kinds(&scripts[0]),
            vec![BlockKind::OnClick, BlockKind::Repeat]
        );
        let rep = &scripts[0][1];
        assert_eq!((rep.dx, rep.dy), (113.0, 24.0));
        assert_eq!(
            kinds(&rep.inside),
            vec![BlockKind::Forward, BlockKind::Hop]
        );
        assert_eq!(rep.inside[0].dx, 148.0);
        assert_eq!(rep.inside[1].dx, 213.0);
    }

    #[test]
    fn caret_repeat_preview_inside_occupied_repeat_grows_outer_and_wraps_body() {
        let mut rep = block(BlockKind::Repeat, 900.0, 180.0);
        rep.inside.push(block(BlockKind::Forward, 130.0, 40.0));
        let mut scripts = vec![vec![block(BlockKind::OnClick, 40.0, 40.0), rep]];
        normalize_sequence(&mut scripts[0]);
        let dock = DockCandidate::InsideRepeat {
            script_idx: 0,
            repeat_path: vec![1],
        };
        let stack = vec![block(BlockKind::Repeat, 300.0, 300.0)];
        let preview = simulate_caret_preview(&scripts, &stack, &dock).unwrap();
        let outer = &preview[0][1];
        assert_eq!(outer.kind, BlockKind::Repeat);
        assert_eq!(kinds(&outer.inside), vec![BlockKind::CaretRepeat]);
        let inner = &outer.inside[0];
        assert_eq!(kinds(&inner.inside), vec![BlockKind::Forward]);
        assert_eq!(outer.dy, 8.0);
        assert_eq!(inner.dy, 24.0);
        assert_eq!(inner.dx, 148.0);
        assert_eq!(inner.inside[0].dx, 183.0);
        assert_eq!(repeat_extents(outer), (276.0, 98.0));
    }

    #[test]
    fn caret_start_preview_prepends_without_displacing_headless_strip() {
        let mut scripts = vec![vec![
            block(BlockKind::Forward, 113.0, 40.0),
            block(BlockKind::Hop, 178.0, 40.0),
        ]];
        normalize_sequence(&mut scripts[0]);
        let dock = DockCandidate::Before { script_idx: 0 };
        let stack = vec![block(BlockKind::OnClick, 40.0, 40.0)];
        let preview = simulate_caret_preview(&scripts, &stack, &dock).unwrap();
        assert_eq!(
            kinds(&preview[0]),
            vec![
                BlockKind::CaretStart,
                BlockKind::Forward,
                BlockKind::Hop
            ]
        );
        assert_eq!((preview[0][0].dx, preview[0][0].dy), (40.0, 40.0));
        assert_eq!(preview[0][1].dx, 113.0);
        assert_eq!(preview[0][2].dx, 178.0);
    }
}
