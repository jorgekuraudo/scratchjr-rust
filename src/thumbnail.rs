//! Software renderer for project/page PNG thumbnails.
//!
//! This is intentionally UI-independent: it rasterises the bundled/project
//! SVG/PNG assets with `resvg`/`image` and composites them into a small
//! 192x144 PNG that mirrors the live stage preview.  The same renderer is used
//! for lobby/export thumbnails and can run headlessly in tests.

use crate::assets::{self, RasterImage};
use crate::model::{Project, SpriteType, STAGE_HEIGHT, STAGE_WIDTH};
use crate::storage::AppStore;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::io::Cursor;

pub const THUMB_W: u32 = 192;
pub const THUMB_H: u32 = 144;

/// Render the first page of a project into PNG bytes.
pub fn render_project_thumbnail(
    store: &AppStore,
    project_id: &str,
    project: &Project,
) -> Result<Vec<u8>, String> {
    render_page_thumbnail(store, project_id, project, 0)
}

/// Render one specific page of a project into PNG bytes (used for the live
/// pages-panel snapshots, matching official `Page.updateThumb`).
pub fn render_page_thumbnail(
    store: &AppStore,
    project_id: &str,
    project: &Project,
    page_index: usize,
) -> Result<Vec<u8>, String> {
    let page = project
        .data
        .pages
        .get(page_index)
        .ok_or_else(|| "page does not exist".to_string())?;
    let mut canvas = Canvas::new(THUMB_W, THUMB_H, [0.749, 0.914, 0.961, 1.0]);
    let sx = THUMB_W as f32 / STAGE_WIDTH;
    let sy = THUMB_H as f32 / STAGE_HEIGHT;

    if let Some(bg) = &page.background {
        if let Some(img) = load_asset(store, project_id, "backgrounds", bg) {
            canvas.draw_raster(&img, 240.0, 180.0, 480.0, 360.0, 0.0, false, 1.0, sx, sy);
        }
    }
    for spr in &page.sprites {
        if !spr.shown || spr.opacity <= 0.02 {
            continue;
        }
        match spr.kind {
            SpriteType::Sprite => {
                if let Some(md5) = &spr.md5 {
                    if let Some(img) = load_asset(store, project_id, "characters", md5) {
                        canvas.draw_raster(
                            &img,
                            spr.x,
                            spr.y,
                            spr.w * spr.scale,
                            spr.h * spr.scale,
                            spr.angle,
                            spr.flip,
                            spr.opacity,
                            sx,
                            sy,
                        );
                    }
                }
            }
            SpriteType::Text => {
                if let Some(t) = &spr.text {
                    if !t.text.is_empty() {
                        let font_bytes =
                            std::fs::read("/System/Library/Fonts/Helvetica.ttc")
                                .or_else(|_| std::fs::read("/System/Library/Fonts/Supplemental/Arial Bold.ttf"))
                                .or_else(|_| std::fs::read(store.assets_root().join("assets/fonts/verdanab.ttf")))
                                .unwrap_or_default();
                        let color = parse_hex(&t.color).unwrap_or([0.1, 0.16, 0.2]);
                        canvas.draw_text(
                            &font_bytes,
                            &t.text,
                            spr.x,
                            spr.y,
                            t.fontsize * spr.scale,
                            color,
                            sx,
                            sy,
                            10000.0,
                        );
                    }
                }
            }
        }
    }
    canvas.encode_png()
}

fn load_asset(
    store: &AppStore,
    project_id: &str,
    category: &str,
    md5: &str,
) -> Option<RasterImage> {
    let path = store.resolve_asset_path(project_id, category, md5)?;
    let bytes = std::fs::read(&path).ok()?;
    let filename = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
    assets::rasterize(filename, &bytes, 2.0).ok()
}

fn parse_hex(s: &str) -> Option<[f32; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() < 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()? as f32 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).ok()? as f32 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).ok()? as f32 / 255.0;
    Some([r, g, b])
}

struct Canvas {
    w: u32,
    h: u32,
    /// Premultiplied linear-ish RGBA in 0..=1 (only RGB matters while opaque).
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: u32, h: u32, bg: [f32; 4]) -> Self {
        Self {
            w,
            h,
            px: vec![bg; (w * h) as usize],
        }
    }

    fn blend(&mut self, x: i32, y: i32, rgb: [f32; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let d = &mut self.px[(y as u32 * self.w + x as u32) as usize];
        let inv = 1.0 - a;
        d[0] = rgb[0] * a + d[0] * inv;
        d[1] = rgb[1] * a + d[1] * inv;
        d[2] = rgb[2] * a + d[2] * inv;
        d[3] = 1.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_raster(
        &mut self,
        img: &RasterImage,
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        angle_deg: f32,
        flip: bool,
        opacity: f32,
        sx: f32,
        sy: f32,
    ) {
        if w <= 0.0 || h <= 0.0 || img.width == 0 || img.height == 0 {
            return;
        }
        let hw = w * 0.5;
        let hh = h * 0.5;
        let rad = angle_deg.to_radians();
        let (sin, cos) = rad.sin_cos();
        let flip_x = if flip { -1.0 } else { 1.0 };
        // Stage-space AABB of the transformed sprite, converted to dest pixels.
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (lx, ly) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
            let lx = lx * flip_x;
            let x = cx + lx * cos - ly * sin;
            let y = cy + lx * sin + ly * cos;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let x0 = (min_x * sx).floor() as i32 - 1;
        let y0 = (min_y * sy).floor() as i32 - 1;
        let x1 = (max_x * sx).ceil() as i32 + 1;
        let y1 = (max_y * sy).ceil() as i32 + 1;
        for py in y0..=y1 {
            for px in x0..=x1 {
                if px < 0 || py < 0 || px >= self.w as i32 || py >= self.h as i32 {
                    continue;
                }
                let stage_x = (px as f32 + 0.5) / sx;
                let stage_y = (py as f32 + 0.5) / sy;
                let dx = stage_x - cx;
                let dy = stage_y - cy;
                let mut lx = dx * cos + dy * sin;
                let ly = -dx * sin + dy * cos;
                if flip {
                    lx = -lx;
                }
                let u = lx / w + 0.5;
                let v = ly / h + 0.5;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let ix = ((u * img.width as f32) as u32).min(img.width - 1);
                let iy = ((v * img.height as f32) as u32).min(img.height - 1);
                let idx = ((iy * img.width + ix) * 4) as usize;
                if idx + 3 >= img.pixels.len() {
                    continue;
                }
                let pr = img.pixels[idx] as f32 / 255.0;
                let pg = img.pixels[idx + 1] as f32 / 255.0;
                let pb = img.pixels[idx + 2] as f32 / 255.0;
                let pa = img.pixels[idx + 3] as f32 / 255.0 * opacity;
                if pa <= 0.001 {
                    continue;
                }
                // RasterImage pixels are premultiplied; un-premultiply for the
                // straight-alpha blend used by this software canvas.
                let straight = [pr / pa, pg / pa, pb / pa].map(|c| c.clamp(0.0, 1.0));
                self.blend(px, py, straight, pa);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        font_bytes: &[u8],
        text: &str,
        cx: f32,
        cy: f32,
        font_size: f32,
        color: [f32; 3],
        sx: f32,
        sy: f32,
        max_width: f32,
    ) {
        let Ok(font) = FontRef::try_from_slice(font_bytes) else {
            return;
        };
        let px_size = (font_size * sx).max(4.0);
        let scale = PxScale::from(px_size);
        let scaled = font.as_scaled(scale);
        let _ = max_width;
        // Official text sprites are always a single line (no wrapping).
        let lines: Vec<String> = vec![text.lines().next().unwrap_or("").to_string()];
        let line_h = px_size * 1.3;
        let total_h = line_h * lines.len().max(1) as f32;
        let start_y = cy * sy - total_h * 0.5;
        for (li, line) in lines.iter().enumerate() {
            let width: f32 = line
                .chars()
                .map(|ch| scaled.h_advance(font.glyph_id(ch)))
                .sum();
            let mut pen_x = cx * sx - width * 0.5;
            let baseline = start_y + li as f32 * line_h + scaled.ascent();
            for ch in line.chars() {
                let gid = font.glyph_id(ch);
                let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline));
                if let Some(outlined) = font.outline_glyph(glyph) {
                    let bounds = outlined.px_bounds();
                    outlined.draw(|gx, gy, coverage| {
                        self.blend(
                            bounds.min.x as i32 + gx as i32,
                            bounds.min.y as i32 + gy as i32,
                            color,
                            coverage,
                        );
                    });
                }
                pen_x += scaled.h_advance(gid);
            }
        }
    }

    fn encode_png(self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity((self.w * self.h * 4) as usize);
        for p in &self.px {
            bytes.push((p[0].clamp(0.0, 1.0) * 255.0).round() as u8);
            bytes.push((p[1].clamp(0.0, 1.0) * 255.0).round() as u8);
            bytes.push((p[2].clamp(0.0, 1.0) * 255.0).round() as u8);
            bytes.push(255);
        }
        let img = image::RgbaImage::from_raw(self.w, self.h, bytes)
            .ok_or_else(|| "invalid thumbnail buffer".to_string())?;
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| format!("cannot encode thumbnail PNG: {e}"))?;
        Ok(out.into_inner())
    }
}

/// Render a sprite's current artwork for a page thumbnail (exposed for tests).
pub fn sprite_thumbnail_size() -> (u32, u32) {
    (THUMB_W, THUMB_H)
}

/// Helper for tests/callers that only have a sprite list.
pub fn project_contains_text(project: &Project) -> bool {
    project
        .data
        .pages
        .iter()
        .any(|p| p.sprites.iter().any(|s| matches!(s.kind, SpriteType::Text)))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::AppStore;

    #[test]
    fn thumbnail_is_embedded_png_with_expected_dimensions() {
        let root = std::env::temp_dir().join(format!(
            "scratchjr-thumb-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
        let store = AppStore::at(root, assets);
        let (id, mut p) = store.create_project("Thumb Test").unwrap();
        p.page_mut().background = Some("Farm.svg".into());
        store.save_project(&id, &mut p).unwrap();
        let md5 = p
            .meta
            .thumbnail
            .as_ref()
            .and_then(|t| t.md5.clone())
            .expect("saved project must reference embedded thumbnail");
        assert!(store.project_media_path(&id, "thumbnails", &md5).is_some());
        let png = render_project_thumbnail(&store, &id, &p).expect("thumbnail render");
        assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47]);
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (THUMB_W, THUMB_H));
        let _ = std::fs::remove_dir_all(store.root());
    }
}
