//! Small immediate-mode drawing toolkit shared by the lobby, editor and
//! overlays.  All layout is authored in a 1024 x 768 virtual canvas (the
//! original desktop window proportions) and scaled uniformly to the viewport.

use crate::assets::rasterize;
pub use eframe::egui::Align2;
use eframe::egui::{
    self, pos2, vec2, Color32, ColorImage, FontFamily, FontId, Mesh, Painter, Pos2, Rect,
    TextureHandle, TextureId, TextureOptions, Vec2,
};
use std::collections::HashMap;
use std::path::Path;

pub const VW: f32 = 1024.0;
pub const VH: f32 = 768.0;

/// Named font family selector.  `family` is one of "roboto", "verdana", or
/// "helvetica"; `bold` picks the bold face.  The default UI font is Roboto to
/// match the official ScratchJr desktop CSS; blocks and balloons use Verdana,
/// and text sprites use Helvetica bold.
pub fn font_family_named(family: &str, bold: bool) -> FontFamily {
    let name = match (family, bold) {
        ("verdana", false) => "verdana",
        ("verdana", true) => "verdana-bold",
        ("helvetica", false) => "helvetica",
        ("helvetica", true) => "helvetica-bold",
        ("roboto-medium", _) => "roboto-medium",
        (_, false) => "roboto",
        (_, true) => "roboto-bold",
    };
    FontFamily::Name(name.into())
}

pub fn font_family(bold: bool) -> FontFamily {
    font_family_named("roboto", bold)
}

pub fn hex_color(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
        Color32::from_rgb(r, g, b)
    } else {
        Color32::WHITE
    }
}

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub origin: Pos2,
    pub scale: f32,
}

impl View {
    /// Fit a 1024x768 canvas into `available`, preserving aspect ratio and
    /// centring with letterbox bars.
    pub fn fit(available: Rect) -> Self {
        let s = (available.width() / VW)
            .min(available.height() / VH)
            .max(0.1);
        let w = VW * s;
        let h = VH * s;
        let origin = pos2(
            available.left() + (available.width() - w) / 2.0,
            available.top() + (available.height() - h) / 2.0,
        );
        Self { origin, scale: s }
    }

    pub fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(
            self.origin.x + x * self.scale,
            self.origin.y + y * self.scale,
        )
    }

    pub fn p(&self, v: Pos2) -> Pos2 {
        self.pt(v.x, v.y)
    }

    pub fn len(&self, n: f32) -> f32 {
        n * self.scale
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pt(x, y), vec2(w * self.scale, h * self.scale))
    }

    pub fn vr(&self, r: Rect) -> Rect {
        self.rect(r.min.x, r.min.y, r.width(), r.height())
    }

    pub fn to_virtual(&self, screen: Pos2) -> Pos2 {
        pos2(
            (screen.x - self.origin.x) / self.scale,
            (screen.y - self.origin.y) / self.scale,
        )
    }

    pub fn canvas_rect(&self) -> Rect {
        self.rect(0.0, 0.0, VW, VH)
    }
}

pub fn vrect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub fn hit(r: Rect, p: Pos2) -> bool {
    r.contains(p)
}

#[derive(Clone, Copy, Debug)]
pub struct TexEntry {
    pub id: TextureId,
    pub logical_w: f32,
    pub logical_h: f32,
    pub pixel_w: u32,
    pub pixel_h: u32,
}

/// Texture cache keyed by a stable string.  `None` means the file was missing
/// or failed to decode; callers draw a visible fallback rather than crashing.
#[derive(Default)]
pub struct Textures {
    entries: HashMap<String, Option<TexEntry>>,
    handles: Vec<TextureHandle>,
}

impl Textures {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_file(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        path: &Path,
        render_scale: f32,
    ) -> Option<TexEntry> {
        if let Some(v) = self.entries.get(key) {
            return *v;
        }
        let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let result = std::fs::read(path)
            .ok()
            .and_then(|bytes| rasterize(filename, &bytes, render_scale).ok())
            .and_then(|img| self.upload(ctx, key, img));
        self.entries.insert(key.to_string(), result);
        result
    }

    pub fn get_bytes(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        filename: &str,
        bytes: &[u8],
        render_scale: f32,
    ) -> Option<TexEntry> {
        if let Some(v) = self.entries.get(key) {
            return *v;
        }
        let result = rasterize(filename, bytes, render_scale)
            .ok()
            .and_then(|img| self.upload(ctx, key, img));
        self.entries.insert(key.to_string(), result);
        result
    }

    /// Look up an already-uploaded texture without touching the filesystem.
    pub fn get_existing(&self, key: &str) -> Option<TexEntry> {
        self.entries.get(key).copied().flatten()
    }

    /// Upload an in-memory raster (used for generated sprite watermarks).
    pub fn get_raster(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        img: crate::assets::RasterImage,
    ) -> Option<TexEntry> {
        if let Some(v) = self.entries.get(key) {
            return *v;
        }
        let result = self.upload(ctx, key, img);
        self.entries.insert(key.to_string(), result);
        result
    }

    fn upload(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        img: crate::assets::RasterImage,
    ) -> Option<TexEntry> {
        let color = ColorImage::from_rgba_premultiplied(
            [img.width as usize, img.height as usize],
            &img.pixels,
        );
        let handle = ctx.load_texture(format!("tex:{key}"), color, TextureOptions::LINEAR);
        let entry = TexEntry {
            id: handle.id(),
            logical_w: img.logical_width,
            logical_h: img.logical_height,
            pixel_w: img.width,
            pixel_h: img.height,
        };
        self.handles.push(handle);
        Some(entry)
    }

    pub fn get_asset(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        path: &Path,
        render_scale: f32,
    ) -> Option<TexEntry> {
        self.get_file(ctx, key, path, render_scale)
    }
}

/// Draw a texture rotated about its center in virtual coordinates.
pub fn image_v_rotated(
    painter: &Painter,
    view: View,
    tex: TexEntry,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    angle_deg: f32,
    tint: Color32,
) {
    let a = angle_deg.to_radians();
    let (s, c) = a.sin_cos();
    let hw = w * 0.5;
    let hh = h * 0.5;
    let local = [
        (-hw, -hh),
        (hw, -hh),
        (hw, hh),
        (-hw, hh),
    ];
    let mut corners = [pos2(0.0, 0.0); 4];
    for (i, (lx, ly)) in local.iter().enumerate() {
        let rx = lx * c - ly * s + cx;
        let ry = lx * s + ly * c + cy;
        corners[i] = view.pt(rx, ry);
    }
    image_quad(painter, tex, corners, tint);
}

/// Draw a built-in texture preserving its intrinsic aspect ratio at a fixed
/// rendered height, centered horizontally inside a box.
pub fn draw_aspect_height(
    painter: &Painter,
    view: View,
    tex: TexEntry,
    box_x: f32,
    box_w: f32,
    y: f32,
    height: f32,
    align_left: bool,
    tint: Color32,
) {
    let aspect = if tex.logical_h > 0.0 {
        tex.logical_w / tex.logical_h
    } else {
        1.0
    };
    let w = height * aspect;
    let x = if align_left {
        box_x
    } else {
        box_x + (box_w - w) * 0.5
    };
    image_v(painter, view, tex, x, y, w, height, tint);
}

/// Draw a texture axis-aligned into screen `rect`.
pub fn image_rect(painter: &Painter, tex: TexEntry, rect: Rect, tint: Color32) {
    painter.image(
        tex.id,
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        tint,
    );
}

/// Draw a texture into an arbitrary screen-space quad (corners clockwise from
/// top-left).  Used for rotated / flipped / scaled sprites.
pub fn image_quad(painter: &Painter, tex: TexEntry, corners: [Pos2; 4], tint: Color32) {
    let mut mesh = Mesh::with_texture(tex.id);
    let uvs = [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ];
    for (p, uv) in corners.iter().zip(uvs.iter()) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *p,
            uv: *uv,
            color: tint,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

/// Draw an image at virtual rect `(x, y, w, h)`.
pub fn image_v(
    painter: &Painter,
    view: View,
    tex: TexEntry,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    tint: Color32,
) {
    image_rect(painter, tex, view.rect(x, y, w, h), tint);
}

/// Draw a texture multiplied by a colour (useful for tinted icons).  `tint`
/// should be a straight RGB colour; alpha 255 keeps the texture's alpha.
pub fn image_v_colored(
    painter: &Painter,
    view: View,
    tex: TexEntry,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Color32,
) {
    painter.image(
        tex.id,
        view.rect(x, y, w, h),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        color,
    );
}

pub fn rounded_rect(
    painter: &Painter,
    view: View,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    fill: Color32,
    stroke: Option<(f32, Color32)>,
) {
    let rect = view.rect(x, y, w, h);
    let rounding = egui::CornerRadius::same((radius * view.scale).round().clamp(0.0, 255.0) as u8);
    painter.add(egui::Shape::rect_filled(rect, rounding, fill));
    if let Some((sw, sc)) = stroke {
        painter.add(egui::Shape::rect_stroke(
            rect,
            rounding,
            egui::Stroke::new(sw * view.scale, sc),
            egui::StrokeKind::Inside,
        ));
    }
}

pub fn rect(
    painter: &Painter,
    view: View,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: Color32,
    stroke: Option<(f32, Color32)>,
) {
    rounded_rect(painter, view, x, y, w, h, 0.0, fill, stroke);
}

pub fn circle(
    painter: &Painter,
    view: View,
    cx: f32,
    cy: f32,
    r: f32,
    fill: Color32,
    stroke: Option<(f32, Color32)>,
) {
    painter.circle_filled(view.pt(cx, cy), view.len(r), fill);
    if let Some((sw, sc)) = stroke {
        painter.circle_stroke(
            view.pt(cx, cy),
            view.len(r),
            egui::Stroke::new(sw * view.scale, sc),
        );
    }
}

pub fn line(painter: &Painter, view: View, a: Pos2, b: Pos2, width: f32, color: Color32) {
    painter.line_segment(
        [view.p(a), view.p(b)],
        egui::Stroke::new(width * view.scale, color),
    );
}

/// Draw single-line text in virtual coordinates.
pub fn text(
    painter: &Painter,
    view: View,
    x: f32,
    y: f32,
    anchor: Align2,
    s: &str,
    size_v: f32,
    color: Color32,
    bold: bool,
) -> Rect {
    text_family(painter, view, x, y, anchor, s, size_v, color, bold, "roboto")
}

pub fn text_family(
    painter: &Painter,
    view: View,
    x: f32,
    y: f32,
    anchor: Align2,
    s: &str,
    size_v: f32,
    color: Color32,
    bold: bool,
    family: &str,
) -> Rect {
    painter.text(
        view.pt(x, y),
        anchor,
        s,
        FontId::new(
            (size_v * view.scale).max(1.0),
            font_family_named(family, bold),
        ),
        color,
    )
}

/// Measure text width in virtual units.
pub fn measure(ctx: &egui::Context, view: View, s: &str, size_v: f32, bold: bool) -> Vec2 {
    measure_family(ctx, view, s, size_v, bold, "roboto")
}

pub fn measure_family(
    ctx: &egui::Context,
    view: View,
    s: &str,
    size_v: f32,
    bold: bool,
    family: &str,
) -> Vec2 {
    let galley = ctx.fonts(|f| {
        f.layout_no_wrap(
            s.to_string(),
            FontId::new(
                (size_v * view.scale).max(1.0),
                font_family_named(family, bold),
            ),
            Color32::WHITE,
        )
    });
    vec2(galley.size().x / view.scale, galley.size().y / view.scale)
}

/// Simple word/character wrapping for project names, speech bubbles and
/// character names.  Returns the number of lines drawn.
pub fn text_wrapped(
    painter: &Painter,
    view: View,
    x: f32,
    y: f32,
    anchor: Align2,
    s: &str,
    size_v: f32,
    color: Color32,
    bold: bool,
    max_width_v: f32,
    line_gap: f32,
) -> (f32, usize) {
    text_wrapped_family(
        painter,
        view,
        x,
        y,
        anchor,
        s,
        size_v,
        color,
        bold,
        max_width_v,
        line_gap,
        "roboto",
    )
}

#[allow(clippy::too_many_arguments)]
pub fn text_wrapped_family(
    painter: &Painter,
    view: View,
    x: f32,
    y: f32,
    anchor: Align2,
    s: &str,
    size_v: f32,
    color: Color32,
    bold: bool,
    max_width_v: f32,
    line_gap: f32,
    family: &str,
) -> (f32, usize) {
    let font = FontId::new(
        (size_v * view.scale).max(1.0),
        font_family_named(family, bold),
    );
    let measure = |s: &str| {
        painter
            .layout_no_wrap(s.to_string(), font.clone(), color)
            .size()
            .x
            / view.scale
    };
    let mut lines: Vec<String> = Vec::new();
    for para in s.split('\n') {
        let mut current = String::new();
        for word in para.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if measure(&candidate) <= max_width_v {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                if measure(word) <= max_width_v {
                    current = word.to_string();
                    continue;
                }
            }
            // Break any token (including CJK runs with no spaces) by characters.
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut test = chunk.clone();
                test.push(ch);
                if measure(&test) > max_width_v && !chunk.is_empty() {
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(ch);
            }
            current = chunk;
        }
        if !current.is_empty() || para.trim().is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let line_h = size_v * 1.18 + line_gap;
    let total = line_h * lines.len() as f32;
    let start_y = match anchor.y() {
        egui::Align::Center => y - total / 2.0,
        egui::Align::Min => y,
        egui::Align::Max => y - total,
    };
    for (i, l) in lines.iter().enumerate() {
        text_family(
            painter,
            view,
            x,
            start_y + line_h * (i as f32 + 0.5),
            Align2([anchor.x(), egui::Align::Center]),
            l,
            size_v,
            color,
            bold,
            family,
        );
    }
    (total, lines.len())
}

/// Push a rounded, shadowed 3D-ish button background; returns whether hovered.
pub fn soft_button(
    painter: &Painter,
    view: View,
    r: Rect,
    fill: Color32,
    border: Color32,
    label: &str,
    size_v: f32,
    text_color: Color32,
) {
    let sr = view.vr(r);
    let radius = egui::CornerRadius::same((10.0 * view.scale).clamp(0.0, 255.0) as u8);
    painter.add(egui::Shape::rect_filled(
        sr.translate(vec2(0.0, 2.0 * view.scale)),
        radius,
        Color32::from_black_alpha(40),
    ));
    painter.add(egui::Shape::rect_filled(sr, radius, fill));
    painter.add(egui::Shape::rect_stroke(
        sr,
        radius,
        egui::Stroke::new(2.0 * view.scale, border),
        egui::StrokeKind::Inside,
    ));
    if !label.is_empty() {
        painter.text(
            sr.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new((size_v * view.scale).max(1.0), font_family(true)),
            text_color,
        );
    }
}

/// Screen-space clipping helper: clip the painter to a virtual rectangle.
pub fn clip_painter(painter: &Painter, view: View, r: Rect) -> Painter {
    let screen = view.vr(r);
    painter.with_clip_rect(screen.intersect(painter.clip_rect()))
}
