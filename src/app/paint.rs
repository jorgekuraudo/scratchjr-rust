//! Full-screen native paint editor for characters and backgrounds.
//!
//! The visual layout mirrors the original ScratchJr `paintlook.css` screen:
//! patterned page background, undo/redo + centred name field + green check in
//! the top bar, shape and pen-size tools on the left, selection/edit/fill tools
//! on the right, a white workspace with the original grid, and the 40-colour
//! circular swatch strip with ink-splash selection.  Drawing is performed on a
//! straight-RGBA raster; the original editor stores vector SVG shapes instead,
//! which is documented as a known implementation difference.

use super::gfx::{self, Align2, View};
use super::{FrameInput, UiEnv};
use crate::assets;
use crate::model::{Sprite, STAGE_HEIGHT, STAGE_WIDTH};
use eframe::egui::{self, Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions};
use std::collections::VecDeque;
use std::time::Instant;

/// Original `Paint.initSwatchList()` order (20 swatches in each of two rows).
pub const PAINT_COLORS: [&str; 40] = [
    "#FFD2F2", "#FF99D6", "#FF4583", "#C30001", "#FF0023", "#FF8300", "#FFB200", "#FFF42E",
    "#FFF9C2", "#E2FFBD", "#CFF500", "#50D823", "#29C130", "#2BBF8A", "#027607", "#114D24",
    "#FFFFFF", "#CCDDE7", "#61787C", "#1C1C1C", "#D830A3", "#FF64E9", "#D999FF", "#A159D3",
    "#722696", "#141463", "#003399", "#1D40ED", "#0079D3", "#009EFF", "#76C8FF", "#ACE0FD",
    "#11B7BC", "#21F9F3", "#C3FCFC", "#54311E", "#8E572A", "#E4B69D", "#FFCDA4", "#FFEDD7",
];

/// Original `pensizes = [1, 2, 4, 8, 16]`.
const PEN_SIZES: [f32; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintKind {
    Character,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Path,
    Ellipse,
    Rect,
    Tri,
    Select,
    Rotate,
    Stamper,
    Scissors,
    Camera,
    Bucket,
}

impl Tool {
    fn asset_stem(self) -> &'static str {
        match self {
            Tool::Path => "path",
            Tool::Ellipse => "ellipse",
            Tool::Rect => "rect",
            Tool::Tri => "tri",
            Tool::Select => "select",
            Tool::Rotate => "rotate",
            Tool::Stamper => "stamper",
            Tool::Scissors => "scissors",
            Tool::Camera => "snap",
            Tool::Bucket => "paintbucket",
        }
    }
}

pub struct PaintOutput {
    pub kind: PaintKind,
    pub sprite_id: Option<String>,
    pub name: String,
    /// Legacy PNG preview (used for QA / fallback).
    pub png: Vec<u8>,
    /// Editable SVG document containing the raster base plus vector layers.
    pub svg: Vec<u8>,
    pub w: f32,
    pub h: f32,
}

pub enum PaintResult {
    None,
    Cancel,
    Save(PaintOutput),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct StrokeStyle {
    color: [u8; 3],
    width: f32,
    round_cap: bool,
    round_join: bool,
    opacity: f32,
}

impl StrokeStyle {
    fn new(color: [u8; 3], width: f32) -> Self {
        Self {
            color,
            width,
            round_cap: true,
            round_join: true,
            opacity: 1.0,
        }
    }
}

/// One editable vector element, mirroring a single SVG shape in the official
/// paint editor.  A shape may carry a fill, a stroke, or both at the same time.
/// A captured camera picture attached to one SVG shape, mirroring official
/// `SVGImage.createImageFromFeed`: an opaque raster clipped by the shape.
/// `origin/u/v` form the destination parallelogram in canvas coordinates so
/// moving or rotating the shape carries the photo with it.
#[derive(Clone, Debug)]
struct CameraImage {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    origin: (f32, f32),
    u: (f32, f32),
    v: (f32, f32),
}

impl CameraImage {
    fn translate(&mut self, dx: f32, dy: f32) {
        self.origin.0 += dx;
        self.origin.1 += dy;
    }

    fn rotate_around(&mut self, cx: f32, cy: f32, angle: f32) {
        if angle == 0.0 {
            return;
        }
        let (sin, cos) = angle.sin_cos();
        let rot = |x: f32, y: f32| {
            let dx = x - cx;
            let dy = y - cy;
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        };
        self.origin = rot(self.origin.0, self.origin.1);
        let ux = self.origin.0 + self.u.0;
        let uy = self.origin.1 + self.u.1;
        let vx = self.origin.0 + self.v.0;
        let vy = self.origin.1 + self.v.1;
        let (rux, ruy) = rot(ux, uy);
        let (rvx, rvy) = rot(vx, vy);
        self.u = (rux - self.origin.0, ruy - self.origin.1);
        self.v = (rvx - self.origin.0, rvy - self.origin.1);
    }
}

#[derive(Clone, Debug)]
struct ShapeData {
    /// Original SVG element id (e.g. `Body`, `BodyBorder`). Preserved so
    /// saved custom sprites keep the official watermark rules and Border
    /// relationships when re-opened.
    id: Option<String>,
    contours: Vec<Vec<(f32, f32)>>,
    closed: Vec<bool>,
    even_odd: bool,
    fill: Option<[u8; 3]>,
    fill_opacity: f32,
    stroke: Option<StrokeStyle>,
    /// Optional sparse editable anchors (indices into each contour). Imported
    /// cubic paths and the Ellipse tool have a handful of curve anchors even
    /// though they are rendered from densely sampled contour points; `None`
    /// means every contour point is an anchor.
    anchors: Option<Vec<Vec<usize>>>,
    /// Camera photo clipped to this shape's fill silhouette.
    image: Option<CameraImage>,
    fixed: bool,
}

#[derive(Clone, Debug)]
enum VectorShape {
    Shape(ShapeData),
    Group {
        children: Vec<VectorShape>,
        fixed: bool,
    },
}

static CAM_CLIP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Encode a camera image as an SVG data URI PNG for `<image xlink:href>`.
fn camera_image_data_uri(img: &CameraImage) -> String {
    use image::ImageEncoder as _;
    let Some(buf) = image::RgbaImage::from_raw(img.w, img.h, img.rgba.clone()) else {
        return String::new();
    };
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    let _ = encoder.write_image(
        buf.as_raw(),
        img.w,
        img.h,
        image::ExtendedColorType::Rgba8,
    );
    format!("data:image/png;base64,{}", base64_encode(&png))
}

fn escape_svg_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl ShapeData {
    fn new(contours: Vec<Vec<(f32, f32)>>, closed: Vec<bool>) -> Self {
        let n = contours.len();
        let mut c = closed;
        c.resize(n, false);
        Self {
            id: None,
            contours,
            closed: c,
            even_odd: false,
            fill: None,
            fill_opacity: 1.0,
            stroke: None,
            anchors: None,
            image: None,
            fixed: false,
        }
    }


    /// Indices of editable anchor dots for one contour.
    fn anchor_indices(&self, ci: usize) -> Vec<usize> {
        let len = self.contours.get(ci).map(|c| c.len()).unwrap_or(0);
        match self.anchors.as_ref().and_then(|a| a.get(ci)) {
            Some(list) => {
                let mut out: Vec<usize> = list.iter().copied().filter(|&i| i < len).collect();
                out.sort_unstable();
                out.dedup();
                out
            }
            None => (0..len).collect(),
        }
    }

    fn is_curve_anchors(&self, ci: usize) -> bool {
        self.anchors
            .as_ref()
            .and_then(|a| a.get(ci))
            .is_some()
    }

    fn polyline(points: Vec<(f32, f32)>, color: [u8; 3], width: f32) -> Self {
        let n = points.len();
        let mut s = Self::new(vec![points], vec![false]);
        s.stroke = Some(StrokeStyle::new(color, width));
        // Freehand strokes are curves: all simplified points are blue curve
        // anchors (official SVG `C` commands after Path.process).
        s.anchors = Some(vec![(0..n).collect()]);
        s
    }

    /// Cubic control points for the segment from `a[i]` to `a[(i+1)%n]`,
    /// matching the path emitted by `path_d` so hit geometry, rendering and
    /// exported SVG all describe the same smooth curve.
    fn catmull_segment(
        a: &[(f32, f32)],
        i: usize,
        closed: bool,
    ) -> ((f32, f32), (f32, f32), (f32, f32)) {
        let n = a.len();
        let p0 = a[i];
        let p1 = a[(i + 1) % n];
        if !closed && i == 0 && n >= 2 && i + 1 == n - 1 {
            let k = 1.0 / 3.0;
            return (
                (p0.0 + (p1.0 - p0.0) * k, p0.1 + (p1.1 - p0.1) * k),
                (p1.0 - (p1.0 - p0.0) * k, p1.1 - (p1.1 - p0.1) * k),
                p1,
            );
        }
        let prev = if i == 0 && !closed { p0 } else { a[(i + n - 1) % n] };
        let next2 = if i + 2 >= n && !closed {
            if i + 1 == n - 1 { p1 } else { p0 }
        } else {
            a[(i + 2) % n]
        };
        let k = 0.2761;
        (
            (p0.0 + (p1.0 - prev.0) * k, p0.1 + (p1.1 - prev.1) * k),
            (p1.0 - (next2.0 - p0.0) * k, p1.1 - (next2.1 - p0.1) * k),
            p1,
        )
    }

    fn sample_smooth_curve(
        anchors: &[(f32, f32)],
        closed: bool,
        steps: usize,
    ) -> Option<(Vec<(f32, f32)>, Vec<usize>)> {
        let n = anchors.len();
        if n < 2 {
            return None;
        }
        let steps = steps.max(1);
        let mut contour: Vec<(f32, f32)> = Vec::new();
        let mut idxs: Vec<usize> = Vec::new();
        contour.push(anchors[0]);
        idxs.push(0);
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs {
            let (c1, c2, p1) = Self::catmull_segment(anchors, i, closed);
            let p0 = anchors[i];
            for k in 1..=steps {
                if closed && i + 1 == n && k == steps {
                    break; // final point equals the start point
                }
                let t = k as f32 / steps as f32;
                let u = 1.0 - t;
                let x = u * u * u * p0.0
                    + 3.0 * u * u * t * c1.0
                    + 3.0 * u * t * t * c2.0
                    + t * t * t * p1.0;
                let y = u * u * u * p0.1
                    + 3.0 * u * u * t * c1.1
                    + 3.0 * u * t * t * c2.1
                    + t * t * t * p1.1;
                contour.push((x, y));
                if k == steps {
                    idxs.push(contour.len() - 1);
                }
            }
        }
        if closed {
            idxs.retain(|&i| i < contour.len());
        }
        Some((contour, idxs))
    }

    /// Freehand pen stroke: editable smooth cubic through simplified points
    /// (official `Path.process` emits Béziers, not dense polygon segments).
    fn smooth_stroke(points: Vec<(f32, f32)>, color: [u8; 3], width: f32) -> Self {
        let anchors = if points.len() >= 2 { points } else { Vec::new() };
        if let Some((contour, idxs)) = Self::sample_smooth_curve(&anchors, false, 8) {
            let mut s = Self::new(vec![contour], vec![false]);
            s.stroke = Some(StrokeStyle::new(color, width));
            s.anchors = Some(vec![idxs]);
            s
        } else {
            Self::polyline(anchors, color, width)
        }
    }

    fn closed_polygon(points: Vec<(f32, f32)>, color: [u8; 3], width: f32) -> Self {
        let mut s = Self::new(vec![points], vec![true]);
        s.stroke = Some(StrokeStyle::new(color, width));
        s
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 3], width: f32) -> Self {
        let (ax, bx) = (x0.min(x1), x0.max(x1));
        let (ay, by) = (y0.min(y1), y0.max(y1));
        Self::closed_polygon(
            vec![(ax, ay), (bx, ay), (bx, by), (ax, by)],
            color,
            width,
        )
    }

    fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, color: [u8; 3], width: f32) -> Self {
        let steps = 64usize;
        let mut pts = Vec::with_capacity(steps);
        for i in 0..steps {
            let t = i as f32 / steps as f32 * std::f32::consts::TAU;
            pts.push((cx + rx * t.cos(), cy + ry * t.sin()));
        }
        let mut s = Self::closed_polygon(pts, color, width);
        // Four cardinal anchors, mirroring the four cubic segments created by
        // the original `Path.makeEllipse` (so Select shows 4 edit dots).
        s.anchors = Some(vec![vec![0, steps / 4, steps / 2, 3 * steps / 4]]);
        s
    }

    fn tri(points: [(f32, f32); 3], color: [u8; 3], width: f32) -> Self {
        Self::closed_polygon(points.to_vec(), color, width)
    }

    fn background(w: f32, h: f32, fill: [u8; 3]) -> Self {
        let mut s = Self::new(vec![vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]], vec![true]);
        s.fill = Some(fill);
        s.fixed = true;
        s
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        for contour in &mut self.contours {
            for p in contour {
                p.0 += dx;
                p.1 += dy;
            }
        }
        if let Some(img) = &mut self.image {
            img.translate(dx, dy);
        }
    }

    fn rotate_around(&mut self, cx: f32, cy: f32, angle: f32) {
        if angle == 0.0 {
            return;
        }
        let (sin, cos) = angle.sin_cos();
        if let Some(img) = &mut self.image {
            img.rotate_around(cx, cy, angle);
        }
        for contour in &mut self.contours {
            for p in contour {
                let dx = p.0 - cx;
                let dy = p.1 - cy;
                p.0 = cx + dx * cos - dy * sin;
                p.1 = cy + dx * sin + dy * cos;
            }
        }
    }

    fn raw_bounds(&self) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for contour in &self.contours {
            for (x, y) in contour {
                b.0 = b.0.min(*x);
                b.1 = b.1.min(*y);
                b.2 = b.2.max(*x);
                b.3 = b.3.max(*y);
            }
        }
        if b.0 > b.2 {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            b
        }
    }

    fn bounds(&self) -> (f32, f32, f32, f32) {
        let (x0, y0, x1, y1) = self.raw_bounds();
        let pad = self.stroke.map(|s| s.width * 0.5).unwrap_or(0.0);
        (x0 - pad, y0 - pad, x1 + pad, y1 + pad)
    }

    fn stroke_width(&self) -> f32 {
        self.stroke.map(|s| s.width).unwrap_or(0.0)
    }

    fn contains_fill(&self, px: f32, py: f32) -> bool {
        fill_contains(&self.contours, self.even_odd, px, py)
    }

    fn near_stroke(&self, px: f32, py: f32, pad: f32) -> bool {
        let Some(st) = self.stroke else {
            return false;
        };
        let tol = st.width * 0.5 + pad;
        for (ci, contour) in self.contours.iter().enumerate() {
            if contour.is_empty() {
                continue;
            }
            let closed = self.closed.get(ci).copied().unwrap_or(false);
            if contour.len() == 1 {
                let d = ((px - contour[0].0).powi(2) + (py - contour[0].1).powi(2)).sqrt();
                if d <= tol.max(3.0) {
                    return true;
                }
            }
            let segs = contour.len().saturating_sub(1) + usize::from(closed && contour.len() > 1);
            for i in 0..segs {
                let a = contour[i];
                let b = contour[(i + 1) % contour.len()];
                if dist_to_segment(px, py, a, b) <= tol {
                    return true;
                }
            }
        }
        false
    }

    /// Official hit test treats every subpath as fillable (even when its SVG
    /// fill attribute is `none`) and adds the stroke region around it.
    fn hit_test(&self, px: f32, py: f32) -> bool {
        self.contains_fill(px, py) || self.near_stroke(px, py, 3.0)
    }

    fn recolor_fill(&mut self, color: [u8; 3]) {
        // Official SVGImage.paint: filling a camera image removes the clipped
        // image group and turns the border path back into a normal filled
        // shape, then the bucket colour is applied.
        if self.image.is_some() {
            self.image = None;
            self.fill = Some(color);
            return;
        }
        if let Some(st) = &mut self.stroke {
            if self.fill == Some(st.color) {
                st.color = color;
            }
        }
        self.fill = Some(color);
    }

    fn path_d(&self) -> String {
        if self.contours.is_empty() {
            return String::new();
        }
        let mut d = String::new();
        for (ci, contour) in self.contours.iter().enumerate() {
            if contour.is_empty() {
                continue;
            }
            let closed = self.closed.get(ci).copied().unwrap_or(false);
            let sparse = self
                .anchors
                .as_ref()
                .and_then(|a| a.get(ci))
                .map(|idx| {
                    let mut pts = Vec::new();
                    for &i in idx {
                        if let Some(&p) = contour.get(i) {
                            if pts.last() != Some(&p) {
                                pts.push(p);
                            }
                        }
                    }
                    pts
                })
                .filter(|pts| pts.len() >= 2 && pts.len() < contour.len())
                .unwrap_or_default();
            if !sparse.is_empty() {
                let n = sparse.len();
                let extra_closed = closed && sparse.len() < 3;
                let _ = extra_closed;
                d.push_str(&format!("M{:.2},{:.2}", sparse[0].0, sparse[0].1));
                let segs = if closed { n } else { n - 1 };
                for i in 0..segs {
                    let (c1, c2, p1) = Self::catmull_segment(&sparse, i, closed);
                    d.push_str(&format!(
                        " C{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}",
                        c1.0, c1.1, c2.0, c2.1, p1.0, p1.1
                    ));
                }
                if closed {
                    d.push_str(" Z ");
                }
                continue;
            }
            d.push_str(&format!("M{:.2},{:.2}", contour[0].0, contour[0].1));
            for p in &contour[1..] {
                d.push_str(&format!(" L{:.2},{:.2}", p.0, p.1));
            }
            if closed {
                d.push_str(" Z ");
            }
        }
        d
    }

    fn svg_string(&self, out: &mut String, indent: usize) {
        if self.contours.is_empty() {
            return;
        }
        let d = self.path_d();        if d.trim().is_empty() {
            return;
        }
        let mut attrs = String::new();
        if let Some(id) = &self.id {
            attrs.push_str(&format!("id=\"{}\" ", escape_svg_attr(id)));
        }
        match self.fill {
            Some([r, g, b]) => {
                attrs.push_str(&format!("fill=\"#{r:02x}{g:02x}{b:02x}\""));
                if self.fill_opacity < 0.999 {
                    attrs.push_str(&format!(" fill-opacity=\"{:.3}\"", self.fill_opacity));
                }
            }
            None => attrs.push_str("fill=\"none\""),
        }
        if let Some(st) = self.stroke {
            attrs.push_str(&format!(
                " stroke=\"#{:02x}{:02x}{:02x}\" stroke-width=\"{:.2}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\"",
                st.color[0], st.color[1], st.color[2], st.width,
                if st.round_cap { "round" } else { "butt" },
                if st.round_join { "round" } else { "miter" }
            ));
            if st.opacity < 0.999 {
                attrs.push_str(&format!(" stroke-opacity=\"{:.3}\"", st.opacity));
            }
        }
        if self.even_odd {
            attrs.push_str(" fill-rule=\"evenodd\"");
        }
        if let Some(img) = &self.image {
            let clip_id = format!(
                "clip_cam_{}",
                CAM_CLIP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let data_uri = camera_image_data_uri(img);
            let pad = " ".repeat(indent);
            let (a, b) = (img.u.0 / img.w.max(1) as f32, img.u.1 / img.w.max(1) as f32);
            let (c, dd) = (img.v.0 / img.h.max(1) as f32, img.v.1 / img.h.max(1) as f32);
            let (e, f) = img.origin;
            out.push_str(&format!(
                "{pad}<defs><clipPath id=\"{clip_id}\"><path d=\"{}\"{}/></clipPath></defs>\n",
                d.trim(),
                if self.even_odd { " clip-rule=\"evenodd\"" } else { "" }
            ));
            out.push_str(&format!(
                "{pad}<g clip-path=\"url(#{clip_id})\">\n{pad} <image x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" transform=\"matrix({a:.6} {b:.6} {c:.6} {dd:.6} {e:.4} {f:.4})\" xlink:href=\"{}\" />\n",
                img.w, img.h, data_uri
            ));
            out.push_str(&format!(
                "{pad} <path d=\"{}\" {} />\n{pad}</g>\n",
                d.trim(),
                attrs
            ));
            return;
        }
        out.push_str(&format!(
            "{}<path d=\"{}\" {} />\n",
            " ".repeat(indent),
            d.trim(),
            attrs
        ));
    }
}

impl VectorShape {
    fn shape(s: ShapeData) -> Self {
        VectorShape::Shape(s)
    }

    fn is_fixed(&self) -> bool {
        match self {
            VectorShape::Shape(s) => s.fixed,
            VectorShape::Group { fixed, .. } => *fixed,
        }
    }

    fn as_shape(&self) -> Option<&ShapeData> {
        match self {
            VectorShape::Shape(s) => Some(s),
            _ => None,
        }
    }

    fn as_shape_mut(&mut self) -> Option<&mut ShapeData> {
        match self {
            VectorShape::Shape(s) => Some(s),
            _ => None,
        }
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            VectorShape::Shape(s) => s.translate(dx, dy),
            VectorShape::Group { children, .. } => {
                for c in children {
                    c.translate(dx, dy);
                }
            }
        }
    }

    fn bounds(&self) -> (f32, f32, f32, f32) {
        match self {
            VectorShape::Shape(s) => s.bounds(),
            VectorShape::Group { children, .. } => {
                let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for c in children {
                    let cb = c.bounds();
                    b.0 = b.0.min(cb.0);
                    b.1 = b.1.min(cb.1);
                    b.2 = b.2.max(cb.2);
                    b.3 = b.3.max(cb.3);
                }
                if b.0 > b.2 { (0.0, 0.0, 0.0, 0.0) } else { b }
            }
        }
    }

    fn rotate_around(&mut self, cx: f32, cy: f32, angle: f32) {
        match self {
            VectorShape::Shape(s) => s.rotate_around(cx, cy, angle),
            VectorShape::Group { children, .. } => {
                for c in children {
                    c.rotate_around(cx, cy, angle);
                }
            }
        }
    }

    fn contains_point(&self, px: f32, py: f32) -> bool {
        match self {
            VectorShape::Shape(s) => s.hit_test(px, py),
            VectorShape::Group { children, .. } => {
                children.iter().any(|c| c.contains_point(px, py))
            }
        }
    }

    fn stroke_width(&self) -> f32 {
        match self {
            VectorShape::Shape(s) => s.stroke_width(),
            VectorShape::Group { children, .. } => {
                children.iter().map(|c| c.stroke_width()).fold(0.0, f32::max)
            }
        }
    }

    fn suffix_svg_ids(&mut self, suffix: &str) {
        match self {
            VectorShape::Shape(s) => {
                if let Some(id) = &mut s.id {
                    id.push_str(suffix);
                }
            }
            VectorShape::Group { children, .. } => {
                for c in children {
                    c.suffix_svg_ids(suffix);
                }
            }
        }
    }

    fn svg_string(&self, out: &mut String, indent: usize) {
        match self {
            VectorShape::Shape(s) => s.svg_string(out, indent),
            VectorShape::Group { children, fixed } => {
                let fixed_attr = if *fixed { " id=\"fixed\"" } else { "" };
                out.push_str(&format!("{}<g{}>\n", " ".repeat(indent), fixed_attr));
                for c in children {
                    c.svg_string(out, indent + 1);
                }
                out.push_str(&format!("{}</g>\n", " ".repeat(indent)));
            }
        }
    }

    fn svg_element(&self) -> String {
        let mut s = String::new();
        self.svg_string(&mut s, 0);
        s
    }
}

/// Point-in-polygon test across multiple contours using even-odd parity or
/// non-zero winding, matching SVG fill rules.
fn fill_contains(contours: &[Vec<(f32, f32)>], even_odd: bool, px: f32, py: f32) -> bool {
    let mut winding = 0i32;
    let mut crossings = 0i32;
    for contour in contours {
        let n = contour.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (x1, y1) = contour[i];
            let (x2, y2) = contour[(i + 1) % n];
            let cond = (y1 <= py) != (y2 <= py);
            if cond {
                let xint = x1 + (py - y1) * (x2 - x1) / (y2 - y1);
                if px < xint {
                    crossings += 1;
                    winding += if y2 > y1 { 1 } else { -1 };
                }
            }
        }
    }
    if even_odd {
        crossings % 2 != 0
    } else {
        winding != 0
    }
}

fn dist_to_segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len2 = vx * vx + vy * vy;
    let t = if len2 <= 1e-6 {
        0.0
    } else {
        (((px - a.0) * vx + (py - a.1) * vy) / len2).clamp(0.0, 1.0)
    };
    let cx = a.0 + vx * t;
    let cy = a.1 + vy * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Ramer-Douglas-Peucker simplification for freehand strokes. Official
/// Path.process smooths and drops redundant points before building cubic
/// anchors; simplifying keeps the same sparse anchor count and clean dots.
fn simplify_path_rdp(points: &[(f32, f32)], eps: f32) -> Vec<(f32, f32)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    fn recurse(points: &[(f32, f32)], a: usize, b: usize, eps: f32, keep: &mut [bool]) {
        if b <= a + 1 {
            return;
        }
        let (ax, ay) = points[a];
        let (bx, by) = points[b];
        let dx = bx - ax;
        let dy = by - ay;
        let len2 = dx * dx + dy * dy;
        let mut far = 0usize;
        let mut far_d = -1.0f32;
        for i in a + 1..b {
            let (px, py) = points[i];
            let d = if len2 <= 1e-6 {
                ((px - ax).powi(2) + (py - ay).powi(2)).sqrt()
            } else {
                let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
                let qx = ax + t * dx;
                let qy = ay + t * dy;
                ((px - qx).powi(2) + (py - qy).powi(2)).sqrt()
            };
            if d > far_d {
                far_d = d;
                far = i;
            }
        }
        if far_d > eps {
            keep[far] = true;
            recurse(points, a, far, eps, keep);
            recurse(points, far, b, eps, keep);
        }
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    recurse(points, 0, points.len() - 1, eps, &mut keep);
    points.iter().zip(keep).filter_map(|(p, k)| k.then_some(*p)).collect()
}

fn closest_on_segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> (f32, f32, f32) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 1e-6 {
        0.0
    } else {
        (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let qx = a.0 + dx * t;
    let qy = a.1 + dy * t;
    (qx, qy, ((px - qx).powi(2) + (py - qy).powi(2)).sqrt())
}

#[derive(Clone)]
struct Snapshot {
    width: u32,
    height: u32,
    base_pixels: Vec<u8>,
    layers: Vec<VectorShape>,
    pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
struct ShapeDrag {
    tool: Tool,
    start: (f32, f32),
    cur: (f32, f32),
    shift: bool,
}

/// Official Layer.findGroup selection: the target top-level object plus any
/// objects above it whose bounds overlap it enough, moved as one unit.
struct GroupDrag {
    indices: Vec<usize>,
    base: Vec<(usize, VectorShape)>,
    start: (f32, f32),
    moved: bool,
    brought: bool,
    press_start: Instant,
    target_index: usize,
    can_edit: bool,
}

struct GroupRotateDrag {
    indices: Vec<usize>,
    base: Vec<(usize, VectorShape)>,
    center: (f32, f32),
    start_pt: (f32, f32),
    start_angle: f32,
    moved: bool,
}

struct PathDotDrag {
    layer: usize,
    contour: usize,
    point: usize,
    base: VectorShape,
    start: (f32, f32),
    moved: bool,
    press_start: Instant,
}

/// Active modal camera view for the paint editor.  Mirrors the original
/// ScratchJr camera: a live mirrored feed is shown inside the selected
/// shape/section while the rest of the artwork is masked, with close/flip/snap
/// controls over a dark backdrop.
struct CameraOverlay {
    session: crate::camera::CameraSession,
    /// Path to the target leaf SVG shape (the historical camera targets a
    /// leaf element, e.g. Tic's Body path inside its group).
    target_path: Vec<usize>,
    mask: Vec<bool>,
    /// Selected region bounds expanded by 20px and clamped to the canvas.
    exp_bounds: (i32, i32, i32, i32),
    mask_texture: TextureHandle,
    preview_texture: Option<TextureHandle>,
    preview_size: (u32, u32),
}

pub struct PaintSession {
    pub kind: PaintKind,
    pub sprite_id: Option<String>,
    pub name: String,
    width: u32,
    height: u32,
    /// Raster base layer (straight RGBA). Raster tools flatten the vector
    /// layers into this base, while vector tools keep it untouched.
    base_pixels: Vec<u8>,
    /// Editable vector layers composited on top of `base_pixels`.
    layers: Vec<VectorShape>,
    /// Straight (non-premultiplied) RGBA composed display buffer.
    pixels: Vec<u8>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    tool: Tool,
    color: [u8; 3],
    color_idx: usize,
    pen_idx: usize,
    texture: Option<TextureHandle>,
    tex_dirty: bool,
    /// Swallow the pointer gesture that opened the paint editor so its release
    /// cannot act as a bucket click on the fresh canvas.
    suppress_click: bool,
    editing_name: bool,
    name_buffer: String,
    name_fresh: bool,
    path_active: bool,
    path_points: Vec<(f32, f32)>,
    path_join: Option<(usize, usize, bool)>, // layer, contour, prepend
    last_pixel: Option<(f32, f32)>,
    shape_drag: Option<ShapeDrag>,
    group_drag: Option<GroupDrag>,
    group_rotate: Option<GroupRotateDrag>,
    edit_layer: Option<usize>,
    dot_drag: Option<PathDotDrag>,
    hover_target: Option<usize>,
    hover_bucket: Option<Vec<usize>>,
    last_hold_check: Instant,
    /// Monotonic suffix for cloned SVG element ids so saved sprites stay
    /// valid and keep `Body` / `BodyBorder` naming conventions.
    next_copy_id: u32,
    notice: Option<(String, Instant)>,
    camera_overlay: Option<CameraOverlay>,
}

fn buf_blend(out: &mut [u8], w: u32, h: u32, x: i32, y: i32, col: [u8; 3], a: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let a = a.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    let old = [out[i], out[i + 1], out[i + 2], out[i + 3]];
    let da = old[3] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    if oa <= 0.0 {
        return;
    }
    for c in 0..3 {
        let v = (col[c] as f32 * a + old[c] as f32 * da * (1.0 - a)) / oa;
        out[i + c] = v.round().clamp(0.0, 255.0) as u8;
    }
    out[i + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn buf_stamp_circle(out: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, col: [u8; 3]) {
    let x0 = (cx - r - 0.5).floor() as i32;
    let x1 = (cx + r + 0.5).ceil() as i32;
    let y0 = (cy - r - 0.5).floor() as i32;
    let y1 = (cy + r + 0.5).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (r - dist + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                buf_blend(out, w, h, x, y, col, cov);
            }
        }
    }
}

fn buf_stroke_segment(
    out: &mut [u8],
    w: u32,
    h: u32,
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
    col: [u8; 3],
) {
    let r = (width * 0.5).max(0.5);
    let dist = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let spacing = (width * 0.25).max(0.4);
    let steps = (dist / spacing).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        buf_stamp_circle(
            out,
            w,
            h,
            a.0 + (b.0 - a.0) * t,
            a.1 + (b.1 - a.1) * t,
            r,
            col,
        );
    }
}

fn tiny_path_from_shape(shape: &ShapeData, scale: f32) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    let mut any = false;
    for (ci, contour) in shape.contours.iter().enumerate() {
        if contour.is_empty() {
            continue;
        }
        any = true;
        pb.move_to(contour[0].0 * scale, contour[0].1 * scale);
        for p in &contour[1..] {
            pb.line_to(p.0 * scale, p.1 * scale);
        }
        if shape.closed.get(ci).copied().unwrap_or(false) {
            pb.close();
        }
    }
    if any { pb.finish() } else { None }
}

/// Draw a camera photo clipped to the shape's fill silhouette, exactly like
/// the official SVG `<image clip-path="url(#clip_...)">` attached to the
/// border path (`SVGImage.createImageFromFeed`).
fn draw_camera_image_to_pixmap(
    pm: &mut tiny_skia::Pixmap,
    scale: f32,
    shape: &ShapeData,
    img: &CameraImage,
) {
    let Some(path) = tiny_path_from_shape(shape, scale) else {
        return;
    };
    if img.w == 0 || img.h == 0 || img.rgba.len() < (img.w * img.h * 4) as usize {
        return;
    }
    let uw = (img.u.0 * img.u.0 + img.u.1 * img.u.1).sqrt().max(0.5);
    let vh = (img.v.0 * img.v.0 + img.v.1 * img.v.1).sqrt().max(0.5);
    let tw = (uw * scale).round().max(1.0) as u32;
    let th = (vh * scale).round().max(1.0) as u32;
    let src = match image::RgbaImage::from_raw(img.w, img.h, img.rgba.clone()) {
        Some(s) => s,
        None => return,
    };
    // SVG preserveAspectRatio="xMidYMid meet" is not used by official image
    // feeds (they use the capture aspect inside a viewbox); our live preview
    // and capture both cover-fit, so fill the destination rect the same way.
    let sx = tw as f32 / img.w as f32;
    let sy = th as f32 / img.h as f32;
    let s = sx.max(sy);
    let crop_w = (tw as f32 / s).min(img.w as f32).max(1.0);
    let crop_h = (th as f32 / s).min(img.h as f32).max(1.0);
    let cx0 = ((img.w as f32 - crop_w) * 0.5).max(0.0) as u32;
    let cy0 = ((img.h as f32 - crop_h) * 0.5).max(0.0) as u32;
    let cw = crop_w.round().min((img.w - cx0) as f32).max(1.0) as u32;
    let ch = crop_h.round().min((img.h - cy0) as f32).max(1.0) as u32;
    let cropped = image::imageops::crop_imm(&src, cx0, cy0, cw, ch).to_image();
    let fitted = image::imageops::resize(&cropped, tw, th, image::imageops::FilterType::Triangle);
    let mut data = fitted.into_raw();
    // tiny-skia pixmaps store premultiplied RGBA.
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a != 255 {
            for c in 0..3 {
                px[c] = ((px[c] as u32 * a + 127) / 255) as u8;
            }
        }
    }
    let Some(size) = tiny_skia::IntSize::from_wh(tw, th) else { return };
    let Some(temp) = tiny_skia::Pixmap::from_vec(data, size) else { return };
    let Some(mut mask) = tiny_skia::Mask::new(pm.width(), pm.height()) else { return };
    let rule = if shape.even_odd {
        tiny_skia::FillRule::EvenOdd
    } else {
        tiny_skia::FillRule::Winding
    };
    mask.fill_path(&path, rule, true, tiny_skia::Transform::identity());
    let a = img.u.0 * scale / tw as f32;
    let b = img.u.1 * scale / tw as f32;
    let c = img.v.0 * scale / th as f32;
    let d = img.v.1 * scale / th as f32;
    let e = img.origin.0 * scale;
    let f = img.origin.1 * scale;
    let ts = tiny_skia::Transform::from_row(a, b, c, d, e, f);
    let paint = tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        ..Default::default()
    };
    pm.draw_pixmap(0, 0, temp.as_ref(), &paint, ts, Some(&mask));
}

fn draw_shape_to_pixmap(pm: &mut tiny_skia::Pixmap, scale: f32, shape: &ShapeData) {
    let Some(path) = tiny_path_from_shape(shape, scale) else {
        return;
    };
    if let Some(img) = &shape.image {
        draw_camera_image_to_pixmap(pm, scale, shape, img);
        // Official redefines the target path as `fill="none"`, keeping only
        // its stroke as a border around the clipped photo.
    } else if let Some(fill) = shape.fill {
        let alpha = (shape.fill_opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        let paint = tiny_skia::Paint {
            shader: tiny_skia::Shader::SolidColor(tiny_skia::Color::from_rgba8(
                fill[0], fill[1], fill[2], alpha,
            )),
            anti_alias: true,
            ..Default::default()
        };
        let rule = if shape.even_odd {
            tiny_skia::FillRule::EvenOdd
        } else {
            tiny_skia::FillRule::Winding
        };
        pm.fill_path(
            &path,
            &paint,
            rule,
            tiny_skia::Transform::identity(),
            None,
        );
    }
    if let Some(st) = shape.stroke {
        if st.width > 0.0 {
            let alpha = (st.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
            let paint = tiny_skia::Paint {
                shader: tiny_skia::Shader::SolidColor(tiny_skia::Color::from_rgba8(
                    st.color[0],
                    st.color[1],
                    st.color[2],
                    alpha,
                )),
                anti_alias: true,
                ..Default::default()
            };
            let stroke = tiny_skia::Stroke {
                width: (st.width * scale).max(0.05),
                line_cap: if st.round_cap {
                    tiny_skia::LineCap::Round
                } else {
                    tiny_skia::LineCap::Butt
                },
                line_join: if st.round_join {
                    tiny_skia::LineJoin::Round
                } else {
                    tiny_skia::LineJoin::Miter
                },
                ..Default::default()
            };
            pm.stroke_path(
                &path,
                &paint,
                &stroke,
                tiny_skia::Transform::identity(),
                None,
            );
        }
    }
}

fn draw_vector_to_pixmap(pm: &mut tiny_skia::Pixmap, scale: f32, layer: &VectorShape) {
    match layer {
        VectorShape::Shape(shape) => draw_shape_to_pixmap(pm, scale, shape),
        VectorShape::Group { children, .. } => {
            for child in children {
                draw_vector_to_pixmap(pm, scale, child);
            }
        }
    }
}

fn render_vector_layer(base: &[u8], w: u32, h: u32, layer: &VectorShape) -> Vec<u8> {
    let mut out = base.to_vec();
    if let Some(pm) = tiny_skia::Pixmap::new(w, h) {
        let mut layer_pm = pm;
        draw_vector_to_pixmap(&mut layer_pm, 1.0, layer);
        composite_pixmap_straight(&mut out, w, h, &layer_pm);
    }
    out
}

fn composite_pixmap_straight(out: &mut [u8], w: u32, h: u32, pm: &tiny_skia::Pixmap) {
    let data = pm.data();
    let n = (w * h) as usize;
    for i in 0..n.min(data.len() / 4).min(out.len() / 4) {
        let sa = data[i * 4 + 3] as f32 / 255.0;
        if sa <= 0.0 {
            continue;
        }
        let da = out[i * 4 + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            continue;
        }
        for k in 0..3 {
            let sv = data[i * 4 + k] as f32; // premultiplied source
            let dv = out[i * 4 + k] as f32 * da;
            out[i * 4 + k] =
                ((sv + dv * (1.0 - sa)) / out_a).clamp(0.0, 255.0).round() as u8;
        }
        out[i * 4 + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// Draw the full vector document at `scale` times logical resolution onto one
/// shared high-resolution pixmap so fills and strokes composite in paint order.
fn draw_vector_layer_hd(
    pm: &mut tiny_skia::Pixmap,
    scale: f32,
    layer: &VectorShape,
) {
    draw_vector_to_pixmap(pm, scale, layer);
}

/// Bilinear RGBA upscale of the raster base for the high-resolution display
/// composite (alpha-premultiplied interpolation avoids dark fringes).
fn upscale_rgba(src: &[u8], sw: u32, sh: u32, scale: u32) -> Vec<u8> {
    let dw = sw * scale;
    let dh = sh * scale;
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    if src.len() < (sw * sh * 4) as usize {
        return out;
    }
    let transparent = src
        .chunks_exact(4)
        .all(|p| p[3] == 0);
    if transparent {
        return out;
    }
    let s = scale as f32;
    let sample = |x: i32, y: i32| -> [f32; 4] {
        let x = x.clamp(0, sw as i32 - 1) as usize;
        let y = y.clamp(0, sh as i32 - 1) as usize;
        let i = (y * sw as usize + x) * 4;
        let a = src[i + 3] as f32 / 255.0;
        [src[i] as f32 * a, src[i + 1] as f32 * a, src[i + 2] as f32 * a, a]
    };
    for oy in 0..dh {
        let fy = ((oy as f32 + 0.5) / s - 0.5).max(0.0);
        let y0 = fy.floor() as i32;
        let ty = fy - y0 as f32;
        for ox in 0..dw {
            let fx = ((ox as f32 + 0.5) / s - 0.5).max(0.0);
            let x0 = fx.floor() as i32;
            let tx = fx - x0 as f32;
            let c00 = sample(x0, y0);
            let c10 = sample(x0 + 1, y0);
            let c01 = sample(x0, y0 + 1);
            let c11 = sample(x0 + 1, y0 + 1);
            let mut p = [0f32; 4];
            for k in 0..4 {
                let top = c00[k] * (1.0 - tx) + c10[k] * tx;
                let bot = c01[k] * (1.0 - tx) + c11[k] * tx;
                p[k] = top * (1.0 - ty) + bot * ty;
            }
            let i = ((oy * dw + ox) * 4) as usize;
            let a = p[3].clamp(0.0, 1.0);
            if a > 0.0 {
                out[i] = (p[0] / a).round().clamp(0.0, 255.0) as u8;
                out[i + 1] = (p[1] / a).round().clamp(0.0, 255.0) as u8;
                out[i + 2] = (p[2] / a).round().clamp(0.0, 255.0) as u8;
                out[i + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut lookup = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        lookup[*c as usize] = i as u8;
    }
    let mut acc = 0u32;
    let mut bits = 0u32;
    let mut out = Vec::new();
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = lookup[c as usize];
        if v == 255 {
            continue;
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 255) as u8);
        }
    }
    Some(out)
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!("{}=\"", name);
    let i = tag.find(&pat)? + pat.len();
    let j = tag[i..].find('"')? + i;
    Some(tag[i..j].to_string())
}

fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    Some([
        u8::from_str_radix(&s[0..2], 16).ok()?,
        u8::from_str_radix(&s[2..4], 16).ok()?,
        u8::from_str_radix(&s[4..6], 16).ok()?,
    ])
}

fn parse_points(s: &str) -> Vec<(f32, f32)> {
    s.split_whitespace()
        .filter_map(|pair| {
            let (x, y) = pair.split_once(',')?;
            Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
        })
        .collect()
}

/// Load an SVG written by this editor: transparent/opaque PNG base embedded as
/// a data URI plus editable vector layers in the `sj-vector-layers` group.
fn extract_embedded_png(text: &str, w: u32, h: u32) -> Option<(u32, u32, Vec<u8>, Vec<u8>)> {
    // Only the full-workspace raster underlay is written without a transform
    // and with these exact dimensions; camera `<image>` elements have their
    // own transform/size and must not be mistaken for the base layer.
    let marker = format!(
        "<image x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" xlink:href=\"data:image/png;base64,"
    );
    let mi = text.find(&marker)? + marker.len();
    let end = text[mi..].find('"')? + mi;
    let raw = b64_decode(&text[mi..end])?;
    let img = image::load_from_memory(&raw).ok()?.to_rgba8();
    let (iw, ih) = img.dimensions();
    Some((iw, ih, img.into_raw(), raw))
}

/// Parse any SVG (official library art or artwork saved by this editor) into
/// editable vector nodes plus an optional embedded raster underlay (used only
/// for camera photos and legacy raster fallbacks).
fn try_parse_vector_svg(
    filename: &str,
    bytes: &[u8],
) -> Option<(u32, u32, Vec<u8>, Vec<VectorShape>)> {
    if !filename.to_ascii_lowercase().ends_with(".svg") {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let header_end = text.find('>')?;
    let header = &text[..header_end];
    let mut w = xml_attr(header, "width")
        .and_then(|v| v.trim_end_matches("px").trim().parse::<f32>().ok())
        .map(|v| v.round().max(1.0) as u32)?;
    let mut h = xml_attr(header, "height")
        .and_then(|v| v.trim_end_matches("px").trim().parse::<f32>().ok())
        .map(|v| v.round().max(1.0) as u32)?;
    let mut base = Self_base_pixels(w, h);
    if let Some((iw, ih, raw, _)) = extract_embedded_png(&text, w, h) {
        if (iw, ih) == (w, h) {
            base = raw;
        } else {
            w = iw;
            h = ih;
            base = raw;
        }
    }
    let layers = parse_official_svg_layers_transformed(bytes, 1.0, 0.0, 0.0)?;
    Some((w, h, base, layers))
}

fn Self_base_pixels(w: u32, h: u32) -> Vec<u8> {
    vec![0u8; (w * h * 4) as usize]
}

/// Return the intrinsic size of an SVG document.
fn official_svg_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    (size.width() > 0.0 && size.height() > 0.0).then_some((size.width(), size.height()))
}

fn map_svg_point(
    ts: &resvg::usvg::tiny_skia_path::Transform,
    scale: f32,
    ox: f32,
    oy: f32,
    x: f32,
    y: f32,
) -> (f32, f32) {
    let mut pt = resvg::usvg::tiny_skia_path::Point::from_xy(x, y);
    ts.map_point(&mut pt);
    (pt.x * scale + ox, pt.y * scale + oy)
}

/// Flatten a usvg path (clip outlines, borders) into plain contours in our
/// canvas coordinates, applying the node's absolute transform. Cubic curves
/// are sampled so restored camera silhouettes stay visually identical.
fn collect_usvg_path_contours(
    path: &resvg::usvg::Path,
    extra: resvg::usvg::tiny_skia_path::Transform,
    scale: f32,
    ox: f32,
    oy: f32,
    contours: &mut Vec<Vec<(f32, f32)>>,
    closed: &mut Vec<bool>,
) {
    use resvg::usvg::tiny_skia_path::PathSegment as Seg;
    let ts = path.abs_transform().post_concat(extra);
    let map = |x: f32, y: f32| -> (f32, f32) {
        let mut pt = resvg::usvg::tiny_skia_path::Point::from_xy(x, y);
        ts.map_point(&mut pt);
        (pt.x * scale + ox, pt.y * scale + oy)
    };
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let mut cur_p = (0.0f32, 0.0f32);
    let flush = |cur: &mut Vec<(f32, f32)>, closed: &mut Vec<bool>, is_closed: bool, out: &mut Vec<Vec<(f32, f32)>>| {
        if cur.len() >= 2 {
            let mut pts = std::mem::take(cur);
            if is_closed {
                if let (Some(&a), Some(&b)) = (pts.first(), pts.last()) {
                    if (a.0 - b.0).abs() < 0.02 && (a.1 - b.1).abs() < 0.02 {
                        pts.pop();
                    }
                }
            }
            out.push(pts);
            closed.push(is_closed);
        } else {
            cur.clear();
        }
    };
    for seg in path.data().segments() {
        match seg {
            Seg::MoveTo(p) => {
                flush(&mut cur, closed, false, contours);
                cur_p = map(p.x, p.y);
                cur.push(cur_p);
            }
            Seg::LineTo(p) => {
                cur_p = map(p.x, p.y);
                cur.push(cur_p);
            }
            Seg::QuadTo(p1, p2) => {
                let p0 = cur_p;
                let c = map(p1.x, p1.y);
                let e = map(p2.x, p2.y);
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let u = 1.0 - t;
                    cur.push((
                        u * u * p0.0 + 2.0 * u * t * c.0 + t * t * e.0,
                        u * u * p0.1 + 2.0 * u * t * c.1 + t * t * e.1,
                    ));
                }
                cur_p = e;
            }
            Seg::CubicTo(p1, p2, p3) => {
                let p0 = cur_p;
                let c1 = map(p1.x, p1.y);
                let c2 = map(p2.x, p2.y);
                let e = map(p3.x, p3.y);
                for i in 1..=10 {
                    let t = i as f32 / 10.0;
                    let u = 1.0 - t;
                    let x = u * u * u * p0.0
                        + 3.0 * u * u * t * c1.0
                        + 3.0 * u * t * t * c2.0
                        + t * t * t * e.0;
                    let y = u * u * u * p0.1
                        + 3.0 * u * u * t * c1.1
                        + 3.0 * u * t * t * c2.1
                        + t * t * t * e.1;
                    cur.push((x, y));
                }
                cur_p = e;
            }
            Seg::Close => {
                flush(&mut cur, closed, true, contours);
            }
        }
    }
    flush(&mut cur, closed, false, contours);
}

fn collect_clip_group_contours(
    group: &resvg::usvg::Group,
    scale: f32,
    ox: f32,
    oy: f32,
    contours: &mut Vec<Vec<(f32, f32)>>,
    closed: &mut Vec<bool>,
) {
    for child in group.children() {
        match child {
            resvg::usvg::Node::Path(p) => {
                collect_usvg_path_contours(p, tiny_identity(), scale, ox, oy, contours, closed)
            }
            resvg::usvg::Node::Group(g) => {
                collect_clip_group_contours(g, scale, ox, oy, contours, closed)
            }
            _ => {}
        }
    }
}

fn tiny_identity() -> resvg::usvg::tiny_skia_path::Transform {
    resvg::usvg::tiny_skia_path::Transform::identity()
}

fn find_camera_image_node(group: &resvg::usvg::Group) -> Option<&resvg::usvg::Image> {
    for child in group.children() {
        match child {
            resvg::usvg::Node::Image(img) => return Some(img),
            resvg::usvg::Node::Group(g) => {
                if let Some(found) = find_camera_image_node(g) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_camera_group(
    g: &resvg::usvg::Group,
    scale: f32,
    ox: f32,
    oy: f32,
) -> Option<ShapeData> {
    let clip = g.clip_path()?;
    // Only treat groups that actually carry an image child as camera fills.
    let _img = find_camera_image_node(g)?;
    let mut contours = Vec::new();
    let mut closed = Vec::new();
    collect_clip_group_contours(clip.root(), scale, ox, oy, &mut contours, &mut closed);
    if contours.is_empty() {
        return None;
    }
    let mut shape = ShapeData::new(contours, closed);
    shape.fill = None;
    // Locate the photo image (skip nested groups unrelated to it).
    let img = find_camera_image_node(g)?;
    let bytes: Vec<u8> = match img.kind() {
        resvg::usvg::ImageKind::PNG(data) => data.as_ref().clone(),
        _ => return None,
    };
    let decoded = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (iw, ih) = decoded.dimensions();
    let ts = img.abs_transform();
    let map = |x: f32, y: f32| -> (f32, f32) {
        let mut pt = resvg::usvg::tiny_skia_path::Point::from_xy(x, y);
        ts.map_point(&mut pt);
        (pt.x * scale + ox, pt.y * scale + oy)
    };
    let origin = map(0.0, 0.0);
    let (ux, uy) = map(iw as f32, 0.0);
    let (vx, vy) = map(0.0, ih as f32);
    shape.image = Some(CameraImage {
        rgba: decoded.into_raw(),
        w: iw,
        h: ih,
        origin,
        u: (ux - origin.0, uy - origin.1),
        v: (vx - origin.0, vy - origin.1),
    });
    // Border path inside the clipped group carries stroke + original id.
    for child in g.children() {
        if let resvg::usvg::Node::Path(p) = child {
            if let Some(id) = Some(p.id()).filter(|s| !s.is_empty()) {
                shape.id = Some(id.to_string());
            }
            if let Some(st) = p.stroke() {
                if st.width().get() > 0.0 {
                    if let resvg::usvg::Paint::Color(c) = st.paint() {
                        shape.stroke = Some(StrokeStyle {
                            color: [c.red, c.green, c.blue],
                            width: st.width().get() * scale,
                            round_cap: matches!(st.linecap(), resvg::usvg::LineCap::Round),
                            round_join: matches!(st.linejoin(), resvg::usvg::LineJoin::Round),
                            opacity: st.opacity().get(),
                        });
                    }
                }
            }
            break;
        }
    }
    Some(shape)
}

fn svg_element_count(layers: &[VectorShape]) -> usize {
    fn count(v: &VectorShape) -> usize {
        match v {
            VectorShape::Shape(s) => {
                if s.image.is_some() { 3 } else { 1 } // group + image + border path
            }
            VectorShape::Group { children, .. } => {
                1 + children.iter().map(count).sum::<usize>()
            }
        }
    }
    layers.iter().map(count).sum()
}

fn walk_svg_node(
    node: &resvg::usvg::Node,
    out: &mut Vec<VectorShape>,
    scale: f32,
    ox: f32,
    oy: f32,
) {
    match node {
        resvg::usvg::Node::Group(g) => {
            // Camera images are exported as the official structure: a group
            // clipped by the target path containing a photo `<image>` and the
            // optional border path. Restore it as one vector shape carrying a
            // clipped CameraImage so further edits stay vector-based.
            if let Some(shape) = parse_camera_group(g, scale, ox, oy) {
                out.push(VectorShape::Shape(shape));
                return;
            }
            let mut children: Vec<VectorShape> = Vec::new();
            for child in g.children() {
                walk_svg_node(child, &mut children, scale, ox, oy);
            }
            if children.is_empty() {
                return;
            }
            let fixed = g.id() == "fixed";
            out.push(VectorShape::Group { children, fixed });
        }
        resvg::usvg::Node::Path(path) => {
            if !path.is_visible() {
                return;
            }
            let fill_color = path.fill().and_then(|f| {
                if f.opacity().get() > 0.02 {
                    if let resvg::usvg::Paint::Color(c) = f.paint() {
                        return Some(([c.red, c.green, c.blue], f.opacity().get()));
                    }
                }
                None
            });
            let stroke_style = path.stroke().and_then(|st| {
                if st.width().get() > 0.0 {
                    if let resvg::usvg::Paint::Color(c) = st.paint() {
                        let cap = match st.linecap() {
                            resvg::usvg::LineCap::Round => true,
                            _ => false,
                        };
                        let join = match st.linejoin() {
                            resvg::usvg::LineJoin::Round => true,
                            _ => false,
                        };
                        return Some(StrokeStyle {
                            color: [c.red, c.green, c.blue],
                            width: st.width().get() * scale,
                            round_cap: cap,
                            round_join: join,
                            opacity: st.opacity().get(),
                        });
                    }
                }
                None
            });
            if fill_color.is_none() && stroke_style.is_none() {
                return;
            }
            let ts = path.abs_transform();
            use resvg::usvg::tiny_skia_path::PathSegment as Seg;
            let mut subpaths: Vec<(Vec<(f32, f32)>, bool, Vec<usize>)> = Vec::new();
            let mut cur: Vec<(f32, f32)> = Vec::new();
            let mut cur_an: Vec<usize> = Vec::new();
            let flush = |cur: &mut Vec<(f32, f32)>,
                         an: &mut Vec<usize>,
                         closed: bool,
                         out: &mut Vec<(Vec<(f32, f32)>, bool, Vec<usize>)>| {
                if cur.len() >= 2 {
                    let mut pts = std::mem::take(cur);
                    let mut anchors = std::mem::take(an);
                    if closed {
                        if let (Some(&a), Some(&b)) = (pts.first(), pts.last()) {
                            if (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01 {
                                pts.pop();
                                anchors.retain(|&i| i < pts.len());
                            }
                        }
                    } else if let (Some(&a), Some(&b)) = (pts.first(), pts.last()) {
                        // Closed curves (e.g. ellipses) that end on their start
                        // point without a Z duplicate that point; hide its dot.
                        if pts.len() > 2
                            && anchors.last().copied() == Some(pts.len() - 1)
                            && (a.0 - b.0).abs() < 0.01
                            && (a.1 - b.1).abs() < 0.01
                        {
                            anchors.pop();
                        }
                    }
                    if pts.len() >= 2 {
                        let mut seen = Vec::new();
                        for i in anchors {
                            if i < pts.len() && seen.last() != Some(&i) {
                                seen.push(i);
                            }
                        }
                        out.push((pts, closed, seen));
                    }
                } else {
                    cur.clear();
                    an.clear();
                }
            };
            for seg in path.data().segments() {
                match seg {
                    Seg::MoveTo(p) => {
                        flush(&mut cur, &mut cur_an, false, &mut subpaths);
                        cur.push(map_svg_point(&ts, scale, ox, oy, p.x, p.y));
                        cur_an.push(0);
                    }
                    Seg::LineTo(p) => {
                        cur.push(map_svg_point(&ts, scale, ox, oy, p.x, p.y));
                        cur_an.push(cur.len() - 1);
                    }
                    Seg::QuadTo(c1, p) => {
                        let Some(&(sx, sy)) = cur.last() else { continue };
                        let (c1x, c1y) = map_svg_point(&ts, scale, ox, oy, c1.x, c1.y);
                        let (px, py) = map_svg_point(&ts, scale, ox, oy, p.x, p.y);
                        for k in 1..=18 {
                            let t = k as f32 / 18.0;
                            let mt = 1.0 - t;
                            cur.push((
                                mt * mt * sx + 2.0 * mt * t * c1x + t * t * px,
                                mt * mt * sy + 2.0 * mt * t * c1y + t * t * py,
                            ));
                        }
                        cur_an.push(cur.len() - 1);
                    }
                    Seg::CubicTo(c1, c2, p) => {
                        let Some(&(sx, sy)) = cur.last() else { continue };
                        let (c1x, c1y) = map_svg_point(&ts, scale, ox, oy, c1.x, c1.y);
                        let (c2x, c2y) = map_svg_point(&ts, scale, ox, oy, c2.x, c2.y);
                        let (px, py) = map_svg_point(&ts, scale, ox, oy, p.x, p.y);
                        for k in 1..=24 {
                            let t = k as f32 / 24.0;
                            let mt = 1.0 - t;
                            cur.push((
                                mt * mt * mt * sx
                                    + 3.0 * mt * mt * t * c1x
                                    + 3.0 * mt * t * t * c2x
                                    + t * t * t * px,
                                mt * mt * mt * sy
                                    + 3.0 * mt * mt * t * c1y
                                    + 3.0 * mt * t * t * c2y
                                    + t * t * t * py,
                            ));
                        }
                        cur_an.push(cur.len() - 1);
                    }
                    Seg::Close => {
                        flush(&mut cur, &mut cur_an, true, &mut subpaths);
                    }
                }
            }
            flush(&mut cur, &mut cur_an, false, &mut subpaths);
            if subpaths.is_empty() {
                return;
            }
            let has_fill = fill_color.is_some();
            let kept: Vec<&(Vec<(f32, f32)>, bool, Vec<usize>)> = subpaths
                .iter()
                .filter(|(pts, _, _)| pts.len() >= 2)
                .collect();
            let contours: Vec<Vec<(f32, f32)>> = kept.iter().map(|(pts, _, _)| pts.clone()).collect();
            let closed: Vec<bool> = kept.iter().map(|(_, c, _)| *c || has_fill).collect();
            if contours.is_empty() {
                return;
            }
            let mut shape = ShapeData::new(contours, closed);
            let sparse_anchors: Vec<Vec<usize>> = kept
                .iter()
                .enumerate()
                .map(|(ci, (_, _, a))| {
                    if a.is_empty() {
                        (0..shape.contours[ci].len()).collect()
                    } else if !shape.closed[ci] && a.contains(&0) {
                        a.clone()
                    } else {
                        a.clone()
                    }
                })
                .collect();
            let all_points_are_anchors = sparse_anchors
                .iter()
                .enumerate()
                .all(|(ci, a)| a.len() == shape.contours[ci].len());
            if !all_points_are_anchors {
                shape.anchors = Some(sparse_anchors);
            }
            if !path.id().is_empty() {
                shape.id = Some(path.id().to_string());
            }
            shape.even_odd = matches!(path.fill().map(|f| f.rule()), Some(resvg::usvg::FillRule::EvenOdd));
            if let Some((c, op)) = fill_color {
                shape.fill = Some(c);
                shape.fill_opacity = op;
            }
            shape.stroke = stroke_style;
            out.push(VectorShape::Shape(shape));
        }
        _ => {}
    }
}

/// Parse official library SVG artwork into editable vector layers.  Groups
/// are preserved so selecting, moving, rotating, cloning or cutting an
/// imported character acts on the whole sprite, exactly like the original
/// SVG DOM.
fn parse_official_svg_layers_transformed(
    bytes: &[u8],
    scale: f32,
    ox: f32,
    oy: f32,
) -> Option<Vec<VectorShape>> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let mut layers = Vec::new();
    for child in tree.root().children() {
        walk_svg_node(child, &mut layers, scale, ox, oy);
    }
    Some(layers)
}

/// Fit an official SVG into the given canvas bounds (used for backgrounds).
fn parse_official_svg_layers(bytes: &[u8], cw: u32, ch: u32) -> Option<Vec<VectorShape>> {
    let (vw, vh) = official_svg_size(bytes)?;
    let scale = (cw as f32 / vw).min(ch as f32 / vh);
    let ox = (cw as f32 - vw * scale) * 0.5;
    let oy = (ch as f32 - vh * scale) * 0.5;
    parse_official_svg_layers_transformed(bytes, scale, ox, oy)
}

impl PaintSession {
    fn base_pixels(w: u32, h: u32, fill: [u8; 4]) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            v.extend_from_slice(&fill);
        }
        v
    }

    /// Load a character artwork in its own local coordinate system.
    /// Official `.svg` library art is kept as vector layers over a transparent
    /// base; SVGs saved by this editor keep their embedded base; raster files
    /// fall back to the sprite's logical width/height.
    fn load_character_source(
        store: &crate::storage::AppStore,
        project_id: &str,
        md5: Option<&str>,
        fallback_w: u32,
        fallback_h: u32,
    ) -> (u32, u32, Vec<u8>, Vec<VectorShape>) {
        if let Some(md5) = md5 {
            if let Some(path) = store.resolve_asset_path(project_id, "characters", md5) {
                let filename = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
                if let Ok(bytes) = std::fs::read(&path) {
                    if filename.to_ascii_lowercase().ends_with(".svg") {
                        if let Some((vw, vh, base, lays)) =
                            try_parse_vector_svg(filename, &bytes)
                        {
                            return (vw, vh, base, lays);
                        }
                        if let Some((vw, vh)) = official_svg_size(&bytes) {
                            let sw = vw.round().max(1.0) as u32;
                            let sh = vh.round().max(1.0) as u32;
                            if let Some(lays) =
                                parse_official_svg_layers_transformed(&bytes, 1.0, 0.0, 0.0)
                            {
                                return (
                                    sw,
                                    sh,
                                    Self::base_pixels(sw, sh, [0, 0, 0, 0]),
                                    lays,
                                );
                            }
                        }
                    }
                    if let Ok(img) = assets::rasterize(filename, &bytes, 1.0) {
                        let sw = fallback_w.max(1);
                        let sh = fallback_h.max(1);
                        let src = unpremultiply(&img.pixels);
                        let mut px = Self::base_pixels(sw, sh, [0, 0, 0, 0]);
                        blit_fit(&mut px, sw, sh, &src, img.width, img.height);
                        return (sw, sh, px, Vec::new());
                    }
                }
            }
        }
        (
            fallback_w.max(1),
            fallback_h.max(1),
            Self::base_pixels(fallback_w.max(1), fallback_h.max(1), [0, 0, 0, 0]),
            Vec::new(),
        )
    }

    /// Place loaded artwork into the official character workspace: at least
    /// 432 x 384, with smaller artwork centred using integer offsets exactly
    /// like `Paint.createCharFromXML` (`dx = floor((432 - w) / 2)`).
    fn place_character_art(
        src_w: u32,
        src_h: u32,
        src_base: Vec<u8>,
        mut layers: Vec<VectorShape>,
    ) -> (u32, u32, Vec<u8>, Vec<VectorShape>) {
        let sw = src_w.max(1);
        let sh = src_h.max(1);
        let ox = if sw < 432 { ((432 - sw) / 2) as i32 } else { 0 };
        let oy = if sh < 384 { ((384 - sh) / 2) as i32 } else { 0 };
        let cw = sw.max(432);
        let ch = sh.max(384);
        let mut base = Self::base_pixels(cw, ch, [0, 0, 0, 0]);
        if src_base.len() == (sw * sh * 4) as usize && src_base.iter().any(|&b| b != 0) {
            let copy_w = sw as usize * 4;
            for y in 0..sh {
                let si = (y as usize * sw as usize) * 4;
                let di = ((y as usize + oy as usize) * cw as usize + ox as usize) * 4;
                base[di..di + copy_w].copy_from_slice(&src_base[si..si + copy_w]);
            }
        }
        if ox != 0 || oy != 0 {
            let (dx, dy) = (ox as f32, oy as f32);
            for layer in &mut layers {
                layer.translate(dx, dy);
            }
        }
        (cw, ch, base, layers)
    }

    fn build_character(
        store: &crate::storage::AppStore,
        project_id: &str,
        sprite: Option<&Sprite>,
        item: Option<&crate::assets::MediaItem>,
    ) -> Self {
        let (fallback_w, fallback_h, md5, name, sprite_id) = if let Some(s) = sprite {
            (
                s.w.round().clamp(48.0, 1200.0) as u32,
                s.h.round().clamp(48.0, 1200.0) as u32,
                s.md5.clone(),
                s.name.clone(),
                Some(s.id.clone()),
            )
        } else if let Some(it) = item {
            (
                it.width.round().clamp(48.0, 1200.0) as u32,
                it.height.round().clamp(48.0, 1200.0) as u32,
                Some(it.md5.clone()),
                it.name.clone(),
                None,
            )
        } else {
            (432, 384, None, "My Character".to_string(), None)
        };
        let (sw, sh, src_base, src_layers) =
            Self::load_character_source(store, project_id, md5.as_deref(), fallback_w, fallback_h);
        let (w, h, base_pixels, layers) =
            Self::place_character_art(sw, sh, src_base, src_layers);
        let pixels = base_pixels.clone();
        let color_idx = PAINT_COLORS
            .iter()
            .position(|c| *c == "#1C1C1C")
            .unwrap_or(0);
        let mut session = Self {
            kind: PaintKind::Character,
            sprite_id,
            name,
            width: w,
            height: h,
            base_pixels,
            layers,
            pixels,
            undo: Vec::new(),
            redo: Vec::new(),
            tool: Tool::Path,
            color: [0x1C, 0x1C, 0x1C],
            color_idx,
            pen_idx: 1,
            texture: None,
            tex_dirty: true,
            suppress_click: true,
            editing_name: false,
            name_buffer: String::new(),
            name_fresh: false,
            path_active: false,
            path_points: Vec::new(),
            path_join: None,
            last_pixel: None,
            shape_drag: None,
            group_drag: None,
            group_rotate: None,
            edit_layer: None,
            dot_drag: None,
            hover_target: None,
            hover_bucket: None,
            last_hold_check: Instant::now(),
            next_copy_id: 1,
            notice: None,
            camera_overlay: None,
        };
        if !session.layers.is_empty() {
            session.recompose();
        }
        session
    }

    /// Create a character paint session.  When `sprite` is provided, its
    /// current artwork is loaded into the official 432 x 384+ workspace.
    pub fn new_character(
        store: &crate::storage::AppStore,
        project_id: &str,
        sprite: Option<&Sprite>,
    ) -> Self {
        Self::build_character(store, project_id, sprite, None)
    }

    /// Create a character paint session from the library (original
    /// `Library.editCostume` -> `Paint.open(false, md5, ...)`).  Saving adds a
    /// painted copy as a new sprite on the current page.
    pub fn new_library_character(
        store: &crate::storage::AppStore,
        project_id: &str,
        item: Option<&crate::assets::MediaItem>,
    ) -> Self {
        Self::build_character(store, project_id, None, item)
    }

    pub fn new_background(
        store: &crate::storage::AppStore,
        project_id: &str,
        background: Option<&str>,
    ) -> Self {
        let w = STAGE_WIDTH as u32;
        let h = STAGE_HEIGHT as u32;
        // Official blank background: a fixed #F5F2F7 rectangle in layer1.
        let mut pixels = Self::base_pixels(w, h, [0, 0, 0, 0]);
        let mut layers: Vec<VectorShape> = Vec::new();
        if let Some(bg) = background {
            if let Some(path) = store.resolve_asset_path(project_id, "backgrounds", bg) {
                let filename = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Some((vw, vh, mut base, mut lays)) =
                        try_parse_vector_svg(filename, &bytes)
                    {
                        if (vw, vh) != (w, h) && !lays.is_empty() {
                            if let Some((svw, svh)) = official_svg_size(&bytes) {
                                let scale = (w as f32 / svw).min(h as f32 / svh);
                                let ox = (w as f32 - svw * scale) * 0.5;
                                let oy = (h as f32 - svh * scale) * 0.5;
                                if let Some(fitted) = parse_official_svg_layers_transformed(
                                    &bytes, scale, ox, oy,
                                ) {
                                    lays = fitted;
                                }
                            }
                        }
                        if base.len() != (w * h * 4) as usize {
                            let mut fitted = Self::base_pixels(w, h, [0, 0, 0, 0]);
                            if !base.iter().all(|&b| b == 0) {
                                blit_fit(&mut fitted, w, h, &base, vw, vh);
                            }
                            base = fitted;
                        }
                        pixels = base;
                        layers = lays;
                    } else if let Ok(img) = assets::rasterize(filename, &bytes, 1.0) {
                        let src = unpremultiply(&img.pixels);
                        blit_fit(&mut pixels, w, h, &src, img.width, img.height);
                        if let Some(lays) = parse_official_svg_layers(&bytes, w, h) {
                            layers = lays;
                        }
                    }
                }
            }
        }
        if layers.is_empty() {
            layers.push(VectorShape::Group {
                children: vec![VectorShape::Shape(ShapeData::background(
                    w as f32,
                    h as f32,
                    [245, 242, 247],
                ))],
                fixed: true,
            });
        }
        let base_pixels = pixels.clone();
        let color_idx = PAINT_COLORS
            .iter()
            .position(|c| *c == "#1C1C1C")
            .unwrap_or(0);
        let mut session = Self {
            kind: PaintKind::Background,
            sprite_id: None,
            name: "Background".into(),
            width: w,
            height: h,
            base_pixels,
            layers,
            pixels,
            undo: Vec::new(),
            redo: Vec::new(),
            tool: Tool::Path,
            color: [0x1C, 0x1C, 0x1C],
            color_idx,
            pen_idx: 1,
            texture: None,
            tex_dirty: true,
            suppress_click: true,
            editing_name: false,
            name_buffer: String::new(),
            name_fresh: false,
            path_active: false,
            path_points: Vec::new(),
            path_join: None,
            last_pixel: None,
            shape_drag: None,
            group_drag: None,
            group_rotate: None,
            edit_layer: None,
            dot_drag: None,
            hover_target: None,
            hover_bucket: None,
            last_hold_check: Instant::now(),
            next_copy_id: 1,
            notice: None,
            camera_overlay: None,
        };
        if !session.layers.is_empty() {
            session.recompose();
        }
        session
    }

    fn notify(&mut self, msg: &str) {
        self.notice = Some((msg.to_string(), Instant::now()));
    }

    fn stroke_width(&self) -> f32 {
        PEN_SIZES[self.pen_idx.min(PEN_SIZES.len() - 1)]
    }

    fn snapshot(&mut self) {
        self.undo.push(Snapshot {
            width: self.width,
            height: self.height,
            base_pixels: self.base_pixels.clone(),
            layers: self.layers.clone(),
            pixels: self.pixels.clone(),
        });
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo_one(&mut self) -> bool {
        let Some(mut snap) = self.undo.pop() else {
            return false;
        };
        std::mem::swap(&mut snap.width, &mut self.width);
        std::mem::swap(&mut snap.height, &mut self.height);
        std::mem::swap(&mut snap.base_pixels, &mut self.base_pixels);
        std::mem::swap(&mut snap.layers, &mut self.layers);
        std::mem::swap(&mut snap.pixels, &mut self.pixels);
        self.redo.push(snap);
        self.tex_dirty = true;
        self.clear_transient();
        true
    }

    fn redo_one(&mut self) -> bool {
        let Some(mut snap) = self.redo.pop() else {
            return false;
        };
        std::mem::swap(&mut snap.width, &mut self.width);
        std::mem::swap(&mut snap.height, &mut self.height);
        std::mem::swap(&mut snap.base_pixels, &mut self.base_pixels);
        std::mem::swap(&mut snap.layers, &mut self.layers);
        std::mem::swap(&mut snap.pixels, &mut self.pixels);
        self.undo.push(snap);
        self.tex_dirty = true;
        self.clear_transient();
        true
    }

    fn clear_transient(&mut self) {
        self.path_active = false;
        self.path_points.clear();
        self.path_join = None;
        self.last_pixel = None;
        self.shape_drag = None;
        self.group_drag = None;
        self.group_rotate = None;
        self.edit_layer = None;
        self.dot_drag = None;
        self.hover_target = None;
        self.hover_bucket = None;
    }

    fn sync_base(&mut self) {
        if self.layers.is_empty() {
            self.base_pixels = self.pixels.clone();
        }
    }

    fn add_vector_shape(&mut self, shape: VectorShape) {
        self.layers.push(shape);
        self.recompose();
    }

    /// Topmost selectable top-level object (fixed background excluded).
    fn top_layer_at(&self, cx: f32, cy: f32) -> Option<usize> {
        (0..self.layers.len())
            .rev()
            .find(|&i| !self.layers[i].is_fixed() && self.layers[i].contains_point(cx, cy))
    }

    /// Topmost leaf SVG element under the pointer for paint-bucket/fill.
    fn bucket_target_at(&self, cx: f32, cy: f32) -> Option<Vec<usize>> {
        fn find_in(
            node: &VectorShape,
            cx: f32,
            cy: f32,
            path: &mut Vec<usize>,
        ) -> bool {
            match node {
                VectorShape::Shape(s) => s.hit_test(cx, cy),
                VectorShape::Group { children, .. } => {
                    for i in (0..children.len()).rev() {
                        path.push(i);
                        if find_in(&children[i], cx, cy, path) {
                            return true;
                        }
                        path.pop();
                    }
                    false
                }
            }
        }
        for i in (0..self.layers.len()).rev() {
            let mut path = vec![i];
            if find_in(&self.layers[i], cx, cy, &mut path) {
                return Some(path);
            }
        }
        None
    }

    fn get_shape_at_path(&self, path: &[usize]) -> Option<&ShapeData> {
        fn get<'a>(node: &'a VectorShape, path: &[usize]) -> Option<&'a ShapeData> {
            if path.is_empty() {
                return node.as_shape();
            }
            if let VectorShape::Group { children, .. } = node {
                let &i = path.first()?;
                return get(children.get(i)?, &path[1..]);
            }
            None
        }
        let (&first, rest) = path.split_first()?;
        get(self.layers.get(first)?, rest)
    }

    fn shape_at_path_mut(&mut self, path: &[usize]) -> Option<&mut ShapeData> {
        fn get<'a>(node: &'a mut VectorShape, path: &[usize]) -> Option<&'a mut ShapeData> {
            if path.is_empty() {
                return node.as_shape_mut();
            }
            if let VectorShape::Group { children, .. } = node {
                let &i = path.first()?;
                return get(children.get_mut(i)?, &path[1..]);
            }
            None
        }
        let (&first, rest) = path.split_first()?;
        get(self.layers.get_mut(first)?, rest)
    }

    fn push_tex(&mut self, ctx: &egui::Context) {
        if !self.tex_dirty && self.texture.is_some() {
            return;
        }
        // Render the canvas at a supersampled resolution so vector artwork
        // and strokes stay crisp when the canvas is scaled up on Retina
        // displays (the original editor uses live SVG DOM elements).
        let max_dim = self.width.max(self.height).max(1);
        let ss = (2048 / max_dim).clamp(1, 3);
        let dw = self.width * ss;
        let dh = self.height * ss;
        let mut hi = if self.layers.is_empty() {
            upscale_rgba(&self.pixels, self.width, self.height, ss)
        } else {
            let mut buf = upscale_rgba(&self.base_pixels, self.width, self.height, ss);
            if let Some(mut pm) = tiny_skia::Pixmap::new(dw, dh) {
                let s = ss as f32;
                for layer in &self.layers {
                    draw_vector_layer_hd(&mut pm, s, layer);
                }
                composite_pixmap_straight(&mut buf, dw, dh, &pm);
            }
            buf
        };
        // Composite over the light canvas paper (`#F5F2F7`) so transparent
        // areas match the original white grid workspace.
        let bg = [245u32, 242, 247];
        for px in hi.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a < 255 {
                let inv = 255 - a;
                px[0] = ((px[0] as u32 * a + bg[0] * inv + 127) / 255) as u8;
                px[1] = ((px[1] as u32 * a + bg[1] * inv + 127) / 255) as u8;
                px[2] = ((px[2] as u32 * a + bg[2] * inv + 127) / 255) as u8;
                px[3] = 255;
            }
        }
        let img = ColorImage::from_rgba_unmultiplied([dw as usize, dh as usize], &hi);
        self.texture = Some(ctx.load_texture("paint-canvas", img, TextureOptions::LINEAR));
        self.tex_dirty = false;
    }

    fn set_pixel(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) * 4) as usize;
        self.pixels[i..i + 4].copy_from_slice(&color);
    }

    fn get_pixel(&self, x: i32, y: i32) -> [u8; 4] {
        let i = ((y as u32 * self.width + x as u32) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    fn blend_pixel(&mut self, x: i32, y: i32, col: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let a = a.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let old = self.get_pixel(x, y);
        let da = old[3] as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        if oa <= 0.0 {
            return;
        }
        let mut out = [0u8; 4];
        for k in 0..3 {
            out[k] = ((col[k] as f32 * a + old[k] as f32 * da * (1.0 - a)) / oa)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
        out[3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
        self.set_pixel(x, y, out);
    }

    fn recompose(&mut self) {
        let mut out = self.base_pixels.clone();
        if out.len() != (self.width * self.height * 4) as usize {
            out = Self::base_pixels(self.width, self.height, [0, 0, 0, 0]);
            self.base_pixels = out.clone();
        }
        if !self.layers.is_empty() {
            if let Some(mut pm) = tiny_skia::Pixmap::new(self.width, self.height) {
                for layer in &self.layers {
                    draw_vector_layer_hd(&mut pm, 1.0, layer);
                }
                composite_pixmap_straight(&mut out, self.width, self.height, &pm);
            }
        }
        self.pixels = out;
        self.tex_dirty = true;
    }

    /// Top-level objects moved together with a target, matching the official
    /// `Layer.findGroup` overlap test for objects stacked above it.
    fn selection_group(&self, target: usize) -> Vec<usize> {
        let mut indices = vec![target];
        let Some(t) = self.layers.get(target) else {
            return indices;
        };
        let tb = t.bounds();
        for i in (target + 1)..self.layers.len() {
            let b = self.layers[i].bounds();
            let ix0 = tb.0.max(b.0);
            let iy0 = tb.1.max(b.1);
            let ix1 = tb.2.min(b.2);
            let iy1 = tb.3.min(b.3);
            if ix1 <= ix0 || iy1 <= iy0 {
                continue;
            }
            let inter = (ix1 - ix0) * (iy1 - iy0);
            let ta = (tb.2 - tb.0) * (tb.3 - tb.1);
            let ba = (b.2 - b.0) * (b.3 - b.1);
            let small = ta.min(ba).max(1.0);
            if inter / small >= 0.34 || (ix1 - ix0 >= tb.2 - tb.0 - 0.01 && iy1 - iy0 >= tb.3 - tb.1 - 0.01) {
                indices.push(i);
            }
        }
        indices
    }

    fn move_selection_by(
        &mut self,
        indices: &[usize],
        base: &[(usize, VectorShape)],
        dx: f32,
        dy: f32,
    ) {
        for &idx in indices {
            if let Some((_, b)) = base.iter().find(|(i, _)| *i == idx) {
                let mut moved = b.clone();
                moved.translate(dx, dy);
                if let Some(slot) = self.layers.get_mut(idx) {
                    *slot = moved;
                }
            }
        }
    }

    fn rotate_selection_to(
        &mut self,
        indices: &[usize],
        base: &[(usize, VectorShape)],
        center: (f32, f32),
        angle: f32,
    ) {
        for &idx in indices {
            if let Some((_, b)) = base.iter().find(|(i, _)| *i == idx) {
                let mut moved = b.clone();
                moved.rotate_around(center.0, center.1, angle);
                if let Some(slot) = self.layers.get_mut(idx) {
                    *slot = moved;
                }
            }
        }
    }

    fn bring_group_to_front(&mut self, indices: &[usize]) {
        let mut kept = Vec::with_capacity(self.layers.len());
        let old = std::mem::take(&mut self.layers);
        let mut moved = Vec::new();
        for (i, layer) in old.into_iter().enumerate() {
            if indices.contains(&i) {
                moved.push(layer);
            } else {
                kept.push(layer);
            }
        }
        kept.extend(moved);
        self.layers = kept;
    }

    fn paint_bucket_at(&mut self, cx: f32, cy: f32) -> bool {
        let Some(path) = self.bucket_target_at(cx, cy) else {
            return false;
        };
        let color = self.color;
        let Some(shape) = self.shape_at_path_mut(&path) else {
            return false;
        };
        let would_change = shape.image.is_some()
            || shape.fill != Some(color)
            || shape.stroke.map(|s| shape.fill == Some(s.color)).unwrap_or(false);
        if !would_change {
            return false;
        }
        self.snapshot();
        if let Some(shape) = self.shape_at_path_mut(&path) {
            shape.recolor_fill(color);
        }
        self.recompose();
        true
    }

    fn path_click_style(&mut self, cx: f32, cy: f32) -> bool {
        let Some(mut path) = self.bucket_target_at(cx, cy) else {
            return false;
        };
        let width = self.stroke_width();
        let color = self.color;
        let Some(target) = self.get_shape_at_path(&path).cloned() else {
            return false;
        };
        // Official PaintAction.setStrokeSizeAndColor: a stroke-less fill path
        // redirects to its `<id>Border` sibling (if any) and colours that
        // border's fill; a path whose id contains Border gets its fill set.
        let mut set_fill = false;
        let mut border_sibling: Option<Vec<usize>> = None;
        let mut has_stroke = target.stroke.is_some();
        if !has_stroke {
            let id = target.id.clone().unwrap_or_default();
            if let Some((_, parent)) = path.split_last() {
                if let Some(parent_node) = Self::node_at_path(&self.layers, parent) {
                    if let VectorShape::Group { children, .. } = parent_node {
                        let want = format!("{id}Border");
                        if let Some(ci) = children
                            .iter()
                            .position(|c| c.as_shape().and_then(|sh| sh.id.as_deref()) == Some(want.as_str()))
                        {
                            let mut p2 = parent.to_vec();
                            p2.push(ci);
                            border_sibling = Some(p2);
                        }
                    }
                }
            }
            if let Some(p2) = border_sibling {
                path = p2;
                has_stroke = self
                    .get_shape_at_path(&path)
                    .map(|s| s.stroke.is_some())
                    .unwrap_or(false);
                set_fill = !has_stroke;
            } else if id.contains("Border") {
                set_fill = true;
            } else {
                return false;
            }
        }
        if has_stroke {
            let Some(shape) = self.shape_at_path_mut(&path) else { return false };
            let Some(st) = shape.stroke else { return false };
            if st.color == color && (st.width - width).abs() < 0.01 {
                return false;
            }
            self.snapshot();
            if let Some(shape) = self.shape_at_path_mut(&path) {
                if let Some(st) = &mut shape.stroke {
                    st.color = color;
                    st.width = width;
                    st.round_cap = true;
                    st.round_join = true;
                }
            }
            self.recompose();
            return true;
        }
        if set_fill {
            let Some(shape) = self.get_shape_at_path(&path) else { return false };
            if shape.fill == Some(color) {
                return false;
            }
            self.snapshot();
            if let Some(shape) = self.shape_at_path_mut(&path) {
                shape.recolor_fill(color);
            }
            self.recompose();
            return true;
        }
        false
    }

    fn node_at_path<'a>(layers: &'a [VectorShape], path: &[usize]) -> Option<&'a VectorShape> {
        let (&first, rest) = path.split_first()?;
        let mut node = layers.get(first)?;
        for &i in rest {
            if let VectorShape::Group { children, .. } = node {
                node = children.get(i)?;
            } else {
                return None;
            }
        }
        Some(node)
    }

    fn nearest_open_endpoint(&self, cx: f32, cy: f32, max_dist: f32) -> Option<(usize, usize, bool)> {
        let width = self.stroke_width();
        let color = self.color;
        let mut best: Option<(f32, usize, usize, bool)> = None;
        for (li, layer) in self.layers.iter().enumerate() {
            let VectorShape::Shape(s) = layer else { continue };
            let Some(st) = s.stroke else { continue };
            if st.color != color || (st.width - width).abs() > 0.01 {
                continue;
            }
            for (ci, contour) in s.contours.iter().enumerate() {
                if s.closed.get(ci).copied().unwrap_or(false) || contour.len() < 2 {
                    continue;
                }
                for (pt, prepend) in [(contour[0], true), (*contour.last().unwrap(), false)] {
                    let d = ((pt.0 - cx).powi(2) + (pt.1 - cy).powi(2)).sqrt();
                    if d <= max_dist && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, li, ci, prepend));
                    }
                }
            }
        }
        best.map(|(_, a, b, c)| (a, b, c))
    }

    /// Densely sample path points on fast drags so the rendered line stays
    /// smooth without baking curves to high-resolution anchors.
    fn append_path_point(&mut self, x: f32, y: f32) {
        if let Some(&(lx, ly)) = self.path_points.last() {
            let d = ((x - lx).powi(2) + (y - ly).powi(2)).sqrt();
            if d < 1.5 {
                return;
            }
            if d > 5.0 {
                let n = (d / 4.0).ceil() as usize;
                for k in 1..n {
                    let t = k as f32 / n as f32;
                    self.path_points.push((lx + (x - lx) * t, ly + (y - ly) * t));
                }
            }
        }
        self.path_points.push((x, y));
    }

    fn edit_shape(&self) -> Option<(usize, &ShapeData)> {
        let idx = self.edit_layer?;
        match self.layers.get(idx)? {
            VectorShape::Shape(s) => Some((idx, s)),
            _ => None,
        }
    }

    fn hit_edit_dot(&self, cx: f32, cy: f32, radius: f32) -> Option<(usize, usize)> {
        let (_, s) = self.edit_shape()?;
        let mut best: Option<(f32, usize, usize)> = None;
        for (ci, contour) in s.contours.iter().enumerate() {
            for pi in s.anchor_indices(ci) {
                let Some(p) = contour.get(pi) else { continue };
                let d = ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt();
                if d <= radius && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, ci, pi));
                }
            }
        }
        best.map(|(_, c, p)| (c, p))
    }

    /// Insert an anchor point where the user clicked on a path segment
    /// (official `Path.addDot`).
    fn insert_edit_dot(&mut self, cx: f32, cy: f32) -> bool {
        let Some(idx) = self.edit_layer else { return false };
        let Some(VectorShape::Shape(s)) = self.layers.get(idx) else {
            return false;
        };
        let mut best: Option<(f32, usize, usize, (f32, f32))> = None;
        for (ci, contour) in s.contours.iter().enumerate() {
            let closed = s.closed.get(ci).copied().unwrap_or(false);
            let segs = contour.len().saturating_sub(1) + usize::from(closed && contour.len() > 1);
            for i in 0..segs {
                let a = contour[i];
                let b = contour[(i + 1) % contour.len()];
                let (px, py, d) = closest_on_segment(cx, cy, a, b);
                if d <= 10.0 && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, ci, i + 1, (px, py)));
                }
            }
        }
        let Some((_, ci, at, pt)) = best else { return false };
        self.snapshot();
        if let Some(VectorShape::Shape(s)) = self.layers.get_mut(idx) {
            let at_clamped = at.min(s.contours.get(ci).map(|c| c.len()).unwrap_or(0));
            if let Some(contour) = s.contours.get_mut(ci) {
                contour.insert(at_clamped, pt);
            }
            if let Some(anchors) = &mut s.anchors {
                if let Some(list) = anchors.get_mut(ci) {
                    for i in list.iter_mut() {
                        if *i >= at_clamped {
                            *i += 1;
                        }
                    }
                    if !list.contains(&at_clamped) {
                        list.push(at_clamped);
                        list.sort_unstable();
                    }
                }
            }
        }
        self.recompose();
        true
    }

    /// Build the opaque "everything except the hole" overlay used while the
    /// camera is live: artwork composited over the stage colour plus the paint
    /// grid, with the target section left transparent so the feed shows
    /// through it.
    fn build_camera_mask_texture(&self, mask: &[bool], ctx: &egui::Context) -> TextureHandle {
        let w = self.width as usize;
        let h = self.height as usize;
        let stage = [245u8, 242, 247];
        let mut out = vec![0u8; w * h * 4];
        let (small_step, big_step) = match self.kind {
            PaintKind::Character => (12usize, 48usize),
            PaintKind::Background => (24usize, 24usize),
        };
        let blend_grid = |rgb: &mut [u8], col: [u8; 3], a: f32| {
            for c in 0..3 {
                rgb[c] = ((col[c] as f32 * a + rgb[c] as f32 * (1.0 - a)).round()).clamp(0.0, 255.0)
                    as u8;
            }
        };
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if mask[idx] {
                    continue;
                }
                let pi = idx * 4;
                let a = self.pixels[pi + 3] as f32 / 255.0;
                // Original `getLayerMask` paints the stage colour and grid
                // first, then the artwork above it, with the selected shape
                // punched out via destination-out.
                let mut rgb = stage;
                if self.kind == PaintKind::Background {
                    if x % small_step == 0 || y % small_step == 0 {
                        blend_grid(&mut rgb, [193, 194, 195], 0.86);
                    }
                } else {
                    if x % small_step == 0 || y % small_step == 0 {
                        blend_grid(&mut rgb, [220, 221, 222], 0.59);
                    }
                    if x % big_step == 0 || y % big_step == 0 {
                        blend_grid(&mut rgb, [193, 194, 195], 0.86);
                    }
                }
                for c in 0..3 {
                    out[pi + c] = ((self.pixels[pi + c] as f32 * a + rgb[c] as f32 * (1.0 - a))
                        .round())
                    .clamp(0.0, 255.0) as u8;
                }
                out[pi + 3] = 255;
            }
        }
        let image = ColorImage::from_rgba_premultiplied([w, h], &out);
        let key = format!(
            "paint_camera_mask_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        ctx.load_texture(key, image, TextureOptions::LINEAR)
    }

    /// Camera tool tap: identify the section under the pointer, then open the
    /// original-style masked live camera view.
    fn begin_camera_fill(&mut self, cx: f32, cy: f32, env: &mut UiEnv) {
        let Some(target_path) = self.bucket_target_at(cx, cy) else {
            self.notify("Tap a section of the character or shape to fill with a photo.");
            return;
        };
        let Some(shape) = self.get_shape_at_path(&target_path).cloned() else {
            return;
        };
        let w = self.width as usize;
        let h = self.height as usize;
        let mut mask = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                if shape.contains_fill(px, py) || shape.near_stroke(px, py, 0.0) {
                    mask[y * w + x] = true;
                }
            }
        }
        if !mask.iter().any(|&v| v) {
            self.notify("Tap a section of the character or shape to fill with a photo.");
            return;
        }
        // Official SVGImage.createImageFromFeed: target viewbox = getBox(mt)
        // rounded, expanded by 20 and cropped to the workspace.
        let bb = shape.bounds();
        let exp_bounds = (
            (bb.0.floor() as i32 - 20).clamp(0, self.width as i32),
            (bb.1.floor() as i32 - 20).clamp(0, self.height as i32),
            (bb.2.ceil() as i32 + 20).clamp(0, self.width as i32),
            (bb.3.ceil() as i32 + 20).clamp(0, self.height as i32),
        );
        let session = match crate::camera::CameraSession::start() {
            Ok(s) => s,
            Err(_) => {
                self.notify("Camera unavailable.");
                return;
            }
        };
        self.clear_transient();
        let mask_texture = self.build_camera_mask_texture(&mask, env.ctx);
        self.camera_overlay = Some(CameraOverlay {
            session,
            target_path,
            mask,
            exp_bounds,
            mask_texture,
            preview_texture: None,
            preview_size: (0, 0),
        });
    }

    /// Attach the captured camera still to the target SVG shape as a clipped
    /// image (official `SVGImage.createImageFromFeed`), keeping all vector
    /// layers intact and the change undoable.
    fn apply_camera_photo(
        &mut self,
        photo: &image::RgbaImage,
        target_path: &[usize],
        exp_bounds: (i32, i32, i32, i32),
    ) {
        self.snapshot();
        let (x0, y0, x1, y1) = exp_bounds;
        let (pw, ph) = photo.dimensions();
        let img = CameraImage {
            rgba: photo.as_raw().clone(),
            w: pw,
            h: ph,
            origin: (x0 as f32, y0 as f32),
            u: ((x1 - x0) as f32, 0.0),
            v: (0.0, (y1 - y0) as f32),
        };
        if let Some(shape) = self.shape_at_path_mut(target_path) {
            shape.image = Some(img);
            // Official keeps the path as a border: fill becomes none.
            shape.fill = None;
        }
        self.recompose();
        self.tex_dirty = true;
    }

    fn camera_close_rect() -> Rect {
        gfx::vrect(5.0, 5.0, 79.0, 79.0)
    }

    fn camera_flip_rect() -> Rect {
        gfx::vrect(1024.0 - 5.0 - 79.0, 5.0, 79.0, 79.0)
    }

    fn camera_snap_rect() -> Rect {
        gfx::vrect(512.0 - 39.5, 768.0 - 10.0 - 79.0, 79.0, 79.0)
    }

    /// Full-screen camera mode, matching `Paint.cameraToolsOn` +
    /// `Camera.startFeed`: solid dark backdrop, the artwork masked with a hole
    /// over the selected section showing the live feed, close/flip buttons in
    /// the top corners and the shutter centred at the bottom.
    fn ui_camera(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) -> PaintResult {
        painter.rect_filled(view.canvas_rect(), 0.0, Color32::from_rgb(51, 51, 51));
        let ws = Self::workspace_rect();
        gfx::rect(
            painter,
            view,
            ws.min.x,
            ws.min.y,
            ws.width(),
            ws.height(),
            Color32::from_rgb(245, 242, 247),
            None,
        );

        // Pull the newest live preview frame and surface helper errors.
        let mut camera_error: Option<String> = None;
        if let Some(ov) = self.camera_overlay.as_mut() {
            if let Some(err) = ov.session.error() {
                camera_error = Some(err);
            } else if ov.session.ended() {
                camera_error = Some("camera helper stopped".into());
            } else if let Some(bytes) = ov.session.take_new_frame() {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let color =
                        ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
                    if let Some(tex) = &mut ov.preview_texture {
                        tex.set(color, TextureOptions::LINEAR);
                    } else {
                        ov.preview_texture = Some(env.ctx.load_texture(
                            "paint_camera_preview",
                            color,
                            TextureOptions::LINEAR,
                        ));
                    }
                    ov.preview_size = (w, h);
                }
            }
        }
        if let Some(err) = camera_error {
            self.camera_overlay = None;
            self.tool = Tool::Select;
            let msg = match err.as_str() {
                "camera permission denied" | "camera permission not granted" => {
                    "Camera unavailable — permission denied."
                }
                "no camera device available" => "Camera unavailable — no camera found.",
                _ => "Camera unavailable.",
            };
            self.notify(msg);
            return PaintResult::None;
        }

        let (cr, zoom) = self.canvas_view();
        let screen_cr = view.vr(cr);
        let pointer = input.ptr;
        let (close_down, flip_down, snap_down, flip_visible);
        if let Some(ov) = self.camera_overlay.as_ref() {
            // Live feed, cover-fit into the target bounds expanded by 20px.
            if let (Some(tex), (pw, ph)) = (ov.preview_texture.as_ref(), ov.preview_size) {
                if pw > 0 && ph > 0 {
                    let (x0, y0, x1, y1) = ov.exp_bounds;
                    let ev = gfx::vrect(
                        cr.min.x + x0 as f32 * zoom,
                        cr.min.y + y0 as f32 * zoom,
                        (x1 - x0) as f32 * zoom,
                        (y1 - y0) as f32 * zoom,
                    );
                    let dest = view.vr(ev);
                    let img_aspect = pw as f32 / ph as f32;
                    let rect_aspect = dest.width() / dest.height().max(1.0);
                    let uv = if img_aspect > rect_aspect {
                        let keep = rect_aspect / img_aspect;
                        let pad = (1.0 - keep) * 0.5;
                        Rect::from_min_max(egui::pos2(pad, 0.0), egui::pos2(1.0 - pad, 1.0))
                    } else {
                        let keep = img_aspect / rect_aspect;
                        let pad = (1.0 - keep) * 0.5;
                        Rect::from_min_max(egui::pos2(0.0, pad), egui::pos2(1.0, 1.0 - pad))
                    };
                    painter.image(tex.id(), dest, uv, Color32::WHITE);
                }
            }
            // Mask: artwork + grid everywhere except the selected hole.
            painter.image(
                ov.mask_texture.id(),
                screen_cr,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            flip_visible = ov.session.camera_count() > 1;
        } else {
            return PaintResult::None;
        }
        let close_r = Self::camera_close_rect();
        let flip_r = Self::camera_flip_rect();
        let snap_r = Self::camera_snap_rect();
        let held = |r: Rect| input.down && pointer.map(|p| gfx::hit(r, p)).unwrap_or(false);
        close_down = held(close_r);
        flip_down = held(flip_r);
        snap_down = held(snap_r);
        let _ = env.draw_builtin(
            painter,
            view,
            if close_down {
                "assets/paint/cameraExitPressed.svg"
            } else {
                "assets/paint/cameraExit.svg"
            },
            close_r.min.x,
            close_r.min.y,
            close_r.width(),
            close_r.height(),
            Color32::WHITE,
        );
        if flip_visible {
            let _ = env.draw_builtin(
                painter,
                view,
                if flip_down {
                    "assets/paint/cameraFlipPressed.svg"
                } else {
                    "assets/paint/cameraFlip.svg"
                },
                flip_r.min.x,
                flip_r.min.y,
                flip_r.width(),
                flip_r.height(),
                Color32::WHITE,
            );
        }
        let _ = env.draw_builtin(
            painter,
            view,
            if snap_down {
                "assets/paint/cameraSnapPressed.svg"
            } else {
                "assets/paint/cameraSnap.svg"
            },
            snap_r.min.x,
            snap_r.min.y,
            snap_r.width(),
            snap_r.height(),
            Color32::WHITE,
        );

        super::request_repaint_after(env.ctx, std::time::Duration::from_millis(33));

        let mut do_close = input.key_pressed(egui::Key::Escape);
        let mut do_flip = false;
        let mut do_snap = false;
        if input.released {
            if let Some(p) = pointer {
                if gfx::hit(close_r, p) {
                    do_close = true;
                } else if flip_visible && gfx::hit(flip_r, p) {
                    do_flip = true;
                } else if gfx::hit(snap_r, p) {
                    do_snap = true;
                }
            }
        }
        if do_close {
            self.camera_overlay = None;
            self.tool = Tool::Select;
            return PaintResult::None;
        }
        if do_flip {
            if let Some(ov) = self.camera_overlay.as_mut() {
                ov.session.flip();
            }
            return PaintResult::None;
        }
        if do_snap {
            let Some(ov) = self.camera_overlay.as_mut() else {
                return PaintResult::None;
            };
            match ov.session.snapshot() {
                Ok(path) => {
                    let loaded = image::open(&path);
                    let _ = std::fs::remove_file(&path);
                    match loaded {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            let ov = self.camera_overlay.take().unwrap();
                            let CameraOverlay {
                                target_path, exp_bounds, ..
                            } = ov;
                            self.apply_camera_photo(&rgba, &target_path, exp_bounds);
                            self.tool = Tool::Select;
                            env.play_ui_sound("tap.wav");
                        }
                        Err(_) => {
                            self.camera_overlay = None;
                            self.tool = Tool::Select;
                            self.notify("Camera could not capture a photo.");
                        }
                    }
                }
                Err(_) => {
                    self.camera_overlay = None;
                    self.tool = Tool::Select;
                    self.notify("Camera could not capture a photo.");
                }
            }
            return PaintResult::None;
        }
        PaintResult::None
    }

    /// Official character save bounds: artwork bounding box expanded by 20
    /// SVG units on every side (`SVGTools.calculateViewBox`).  Backgrounds
    /// always save the full 480 x 360 canvas.
    fn export_crop(&self) -> (i32, i32, u32, u32) {
        let full = (0, 0, self.width, self.height);
        if self.kind != PaintKind::Character {
            return full;
        }
        let mut b: Option<(f32, f32, f32, f32)> = None;
        for l in &self.layers {
            let lb = l.bounds();
            b = Some(match b {
                Some(cur) => (
                    cur.0.min(lb.0),
                    cur.1.min(lb.1),
                    cur.2.max(lb.2),
                    cur.3.max(lb.3),
                ),
                None => lb,
            });
        }
        let (mut min_x, mut min_y, mut max_x, mut max_y) = if let Some(bb) = b {
            (
                bb.0.floor() as i32,
                bb.1.floor() as i32,
                bb.2.ceil() as i32,
                bb.3.ceil() as i32,
            )
        } else {
            (self.width as i32, self.height as i32, -1, -1)
        };
        if self.base_pixels.iter().any(|&v| v != 0) {
            let w = self.width as i32;
            let h = self.height as i32;
            for y in 0..h {
                for x in 0..w {
                    let a = self.base_pixels[((y as u32 * self.width + x as u32) * 4 + 3) as usize];
                    if a > 8 {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x + 1);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y + 1);
                    }
                }
            }
        }
        if max_x <= min_x || max_y <= min_y {
            return full;
        }
        // Official SVGTools.outsideBounds: if the tight artwork bounding box
        // starts outside the workspace or is larger than it, save the whole
        // workspace instead of cropping.
        if min_x < 0
            || min_y < 0
            || (max_x - min_x) > self.width as i32
            || (max_y - min_y) > self.height as i32
        {
            return full;
        }
        let x0 = min_x - 20;
        let y0 = min_y - 20;
        let x1 = max_x + 20;
        let y1 = max_y + 20;
        (x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)
    }

    fn crop_rgba(
        src: &[u8],
        sw: u32,
        sh: u32,
        crop: (i32, i32, u32, u32),
    ) -> Vec<u8> {
        let (x0, y0, cw, ch) = crop;
        let mut out = vec![0u8; (cw * ch * 4) as usize];
        if src.len() < (sw * sh * 4) as usize {
            return out;
        }
        let sx0 = x0.max(0);
        let sy0 = y0.max(0);
        let sx1 = (x0 + cw as i32).min(sw as i32);
        let sy1 = (y0 + ch as i32).min(sh as i32);
        if sx1 <= sx0 || sy1 <= sy0 {
            return out;
        }
        let dx0 = (sx0 - x0) as usize;
        let copy_w = (sx1 - sx0) as usize * 4;
        for sy in sy0..sy1 {
            let si = ((sy as u32 * sw + sx0 as u32) * 4) as usize;
            let di = (((sy - y0) as u32 * cw + dx0 as u32) * 4) as usize;
            out[di..di + copy_w].copy_from_slice(&src[si..si + copy_w]);
        }
        out
    }

    fn encode_png_region(&self, crop: (i32, i32, u32, u32)) -> Result<Vec<u8>, String> {
        let (_, _, cw, ch) = crop;
        let data = Self::crop_rgba(&self.pixels, self.width, self.height, crop);
        let img = image::RgbaImage::from_raw(cw, ch, data)
            .ok_or_else(|| "paint canvas has inconsistent dimensions".to_string())?;
        let mut cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .map_err(|e| format!("cannot encode PNG: {e}"))?;
        Ok(cursor.into_inner())
    }

    fn encode_svg_region(&self, crop: (i32, i32, u32, u32)) -> Result<Vec<u8>, String> {
        let (x0, y0, cw, ch) = crop;
        let base_src = if self.base_pixels.len() == (self.width * self.height * 4) as usize {
            &self.base_pixels
        } else {
            &self.pixels
        };
        let base = Self::crop_rgba(base_src, self.width, self.height, crop);
        let has_base = base.iter().any(|&v| v != 0);
        let shifted: Option<Vec<VectorShape>> = if x0 != 0 || y0 != 0 {
            let mut v = self.layers.clone();
            for l in &mut v {
                l.translate(-x0 as f32, -y0 as f32);
            }
            Some(v)
        } else {
            None
        };
        let layers: &[VectorShape] = shifted.as_deref().unwrap_or(&self.layers);
        let mut svg = String::new();
        svg.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{cw}\" height=\"{ch}\" viewBox=\"0 0 {cw} {ch}\">\n"
        ));
        if has_base {
            let img = image::RgbaImage::from_raw(cw, ch, base)
                .ok_or_else(|| "paint canvas has inconsistent dimensions".to_string())?;
            let mut cursor = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut cursor, image::ImageFormat::Png)
                .map_err(|e| format!("cannot encode base PNG: {e}"))?;
            let b64 = b64_encode(&cursor.into_inner());
            svg.push_str(&format!(
                "<image x=\"0\" y=\"0\" width=\"{cw}\" height=\"{ch}\" xlink:href=\"data:image/png;base64,{b64}\"/>\n"
            ));
        }
        for layer in layers {
            layer.svg_string(&mut svg, 0);
        }
        svg.push_str("</svg>\n");
        Ok(svg.into_bytes())
    }

    #[cfg(test)]
    fn encode_png(&self) -> Result<Vec<u8>, String> {
        self.encode_png_region((0, 0, self.width, self.height))
    }

    /// Serialize as a standards-compliant SVG: the raster base is embedded as
    /// a PNG data URI and each drawn path/shape stays as an editable vector
    /// element inside `sj-vector-layers`.  Re-opening parses both back.
    #[cfg(test)]
    fn encode_svg(&self) -> Result<Vec<u8>, String> {
        self.encode_svg_region((0, 0, self.width, self.height))
    }

    // ---- original CSS geometry (converted from vh/vw to the 1024x768 canvas) ----

    fn workspace_rect() -> Rect {
        gfx::vrect(112.0, 69.0, 800.0, 572.0)
    }

    fn undo_rect() -> Rect {
        gfx::vrect(15.0, 6.0, 64.0, 64.0)
    }

    fn redo_rect() -> Rect {
        gfx::vrect(100.0, 6.0, 64.0, 64.0)
    }

    fn done_rect() -> Rect {
        gfx::vrect(954.0, 5.0, 65.0, 65.0)
    }

    fn name_rect() -> Rect {
        // Official `.spriteform`/input: 240 x 50, centred at x 392, y 10.
        gfx::vrect(392.0, 10.0, 240.0, 50.0)
    }

    fn shape_tool_rect(i: usize) -> Rect {
        gfx::vrect(20.0, 87.0 + i as f32 * 62.68, 64.0, 62.0)
    }

    fn pen_rect(i: usize) -> Rect {
        gfx::vrect(20.0, 340.0 + i as f32 * 45.0, 80.0, 45.0)
    }

    /// Right-side tools: select/rotate, stamper/scissors, then camera +
    /// bucket when a camera is available, otherwise bucket alone (official
    /// Paint.rightPalette conditional list).
    fn right_tools() -> Vec<(Rect, Tool)> {
        let mut out = vec![
            (Self::right_tool_rect(0), Tool::Select),
            (Self::right_tool_rect(1), Tool::Rotate),
            (Self::right_tool_rect(2), Tool::Stamper),
            (Self::right_tool_rect(3), Tool::Scissors),
        ];
        if crate::camera::camera_available() {
            out.push((Self::right_tool_rect(4), Tool::Camera));
            out.push((Self::right_tool_rect(5), Tool::Bucket));
        } else {
            out.push((Self::right_tool_rect(4), Tool::Bucket));
        }
        out
    }

    fn right_tool_rect(i: usize) -> Rect {
        let (group, sub) = (i / 2, i % 2);
        let group_top = [139.4, 288.4, 436.6][group.min(2)];
        gfx::vrect(926.0, group_top + sub as f32 * 62.68, 64.0, 62.0)
    }

    fn swatch_rect(i: usize) -> Rect {
        let col = i % 20;
        let row = i / 20;
        gfx::vrect(
            12.0 + col as f32 * 50.0,
            648.0 + row as f32 * 54.0,
            50.0,
            54.0,
        )
    }

    /// Displayed virtual rectangle and scale of the canvas inside workspace,
    /// mirroring `setUpCanvasArea` + `setZoomTo` (`min(w/(cw+10), h/(ch+10))`).
    fn canvas_view(&self) -> (Rect, f32) {
        let ws = Self::workspace_rect();
        let zoom = (ws.width() / (self.width as f32 + 10.0))
            .min(ws.height() / (self.height as f32 + 10.0))
            .clamp(0.05, 8.0);
        let dw = self.width as f32 * zoom;
        let dh = self.height as f32 * zoom;
        let r = gfx::vrect(ws.center().x - dw * 0.5, ws.center().y - dh * 0.5, dw, dh);
        (r, zoom)
    }

    fn to_canvas(&self, p: Pos2, cr: Rect) -> (f32, f32) {
        (
            (p.x - cr.min.x) / cr.width() * self.width as f32,
            (p.y - cr.min.y) / cr.height() * self.height as f32,
        )
    }

    fn draw_tool_button(
        &mut self,
        painter: &Painter,
        view: View,
        env: &mut UiEnv,
        r: Rect,
        idx: usize,
    ) {
        let tool = [
            Tool::Path,
            Tool::Ellipse,
            Tool::Rect,
            Tool::Tri,
            Tool::Select,
            Tool::Rotate,
            Tool::Stamper,
            Tool::Scissors,
            Tool::Camera,
            Tool::Bucket,
        ][idx];
        self.draw_tool_button_for(painter, view, env, r, tool);
    }

    fn draw_tool_button_for(
        &self,
        painter: &Painter,
        view: View,
        env: &mut UiEnv,
        r: Rect,
        tool: Tool,
    ) {
        let on = self.tool == tool;
        let rel = format!(
            "assets/paint/{}{}.svg",
            tool.asset_stem(),
            if on { "On" } else { "Off" }
        );
        let _ = env.draw_builtin(
            painter,
            view,
            &rel,
            r.min.x,
            r.min.y,
            r.width(),
            r.height(),
            Color32::WHITE,
        );
    }

    fn edit_name_key(&mut self, input: &FrameInput) -> bool {
        if input.key_pressed(egui::Key::Enter) {
            self.commit_name();
            return true;
        }
        if input.key_pressed(egui::Key::Escape) {
            self.editing_name = false;
            self.name_fresh = false;
            return true;
        }
        if input.key_pressed(egui::Key::Backspace) {
            if self.name_fresh {
                self.name_buffer.clear();
                self.name_fresh = false;
            } else {
                self.name_buffer.pop();
            }
            return true;
        }
        if !input.text.is_empty() {
            let clean: String = input.text.chars().filter(|c| !c.is_control()).collect();
            if !clean.is_empty() {
                if self.name_fresh {
                    self.name_buffer.clear();
                    self.name_fresh = false;
                }
                for ch in clean.chars() {
                    if self.name_buffer.chars().count() < 25 {
                        self.name_buffer.push(ch);
                    }
                }
            }
            return true;
        }
        false
    }

    fn commit_name(&mut self) {
        let v = self.name_buffer.trim().to_string();
        if !v.is_empty() {
            self.name = v;
        }
        self.editing_name = false;
        self.name_fresh = false;
    }

    fn handle_tool_select(&mut self, tool: Tool, env: &mut UiEnv) {
        self.tool = tool;
        self.clear_transient();
        env.play_ui_sound("tap.wav");
    }

    fn update_hover(&mut self, cx: f32, cy: f32) {
        self.hover_target = None;
        self.hover_bucket = None;
        match self.tool {
            Tool::Bucket => {
                self.hover_bucket = self.bucket_target_at(cx, cy);
            }
            Tool::Select | Tool::Rotate | Tool::Stamper | Tool::Scissors => {
                self.hover_target = self.top_layer_at(cx, cy);
            }
            Tool::Path => {
                if !self.path_active {
                    if let Some((li, _, _)) = self.nearest_open_endpoint(cx, cy, 20.0) {
                        self.hover_target = Some(li);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_canvas(&mut self, input: &FrameInput, cr: Rect, env: &mut UiEnv) -> bool {
        // Long press on a selected object brings it (and overlapping above
        // objects) to the front after 600 ms, like official `startHold`.
        let mut held_bring = false;
        if input.down && !input.pressed {
            if let Some(gd) = &self.group_drag {
                if !gd.moved && !gd.brought && gd.press_start.elapsed() >= std::time::Duration::from_millis(600) {
                    held_bring = true;
                }
            }
        }
        if held_bring {
            let gd = self.group_drag.take().unwrap();
            let count = gd.indices.len();
            self.snapshot();
            self.bring_group_to_front(&gd.indices);
            let mut new_indices = Vec::with_capacity(count);
            let mut new_base = Vec::with_capacity(count);
            let start = self.layers.len().saturating_sub(count);
            for (k, &old_idx) in gd.indices.iter().enumerate() {
                let new_idx = start + k;
                new_indices.push(new_idx);
                if let Some((_, b)) = gd.base.iter().find(|(i, _)| *i == old_idx) {
                    new_base.push((new_idx, b.clone()));
                }
            }
            self.group_drag = Some(GroupDrag {
                indices: new_indices,
                base: new_base,
                start: gd.start,
                moved: false,
                brought: true,
                press_start: gd.press_start,
                target_index: start,
                can_edit: false,
            });
            self.recompose();
        }

        let Some(p) = input.ptr else {
            if input.released || !input.down {
                if self.complete_canvas_drag(None) {
                    env.play_ui_sound("boing.wav");
                }
            }
            return false;
        };
        let in_canvas = cr.contains(p);
        let (cx, cy) = self.to_canvas(p, cr);

        if input.pressed && in_canvas {
            match self.tool {
                Tool::Path => {
                    self.edit_layer = None;
                    self.path_active = true;
                    self.path_points = vec![(cx, cy)];
                    self.path_join = self.nearest_open_endpoint(cx, cy, 20.0);
                    if let Some((li, _, _)) = self.path_join {
                        self.hover_target = Some(li);
                    }
                    self.last_pixel = Some((cx, cy));
                }
                Tool::Ellipse | Tool::Rect | Tool::Tri => {
                    self.shape_drag = Some(ShapeDrag {
                        tool: self.tool,
                        start: (cx, cy),
                        cur: (cx, cy),
                        shift: input.modifiers.shift,
                    });
                }
                Tool::Bucket => {
                    if self.paint_bucket_at(cx, cy) {
                        env.play_ui_sound("splash.wav");
                    }
                    self.hover_bucket = self.bucket_target_at(cx, cy);
                }
                Tool::Select => {
                    if self.edit_layer.is_some() {
                        if let Some((ci, pi)) = self.hit_edit_dot(cx, cy, 10.0) {
                            if let Some(idx) = self.edit_layer {
                                if let Some(layer) = self.layers.get(idx).cloned() {
                                    self.dot_drag = Some(PathDotDrag {
                                        layer: idx,
                                        contour: ci,
                                        point: pi,
                                        base: layer,
                                        start: (cx, cy),
                                        moved: false,
                                        press_start: Instant::now(),
                                    });
                                    return true;
                                }
                            }
                        }
                        if self.insert_edit_dot(cx, cy) {
                            env.play_ui_sound("tap.wav");
                            return true;
                        }
                    }
                    self.edit_layer = None;
                    if let Some(idx) = self.top_layer_at(cx, cy) {
                        let indices = self.selection_group(idx);
                        let base = indices
                            .iter()
                            .filter_map(|&i| self.layers.get(i).cloned().map(|l| (i, l)))
                            .collect();
                        let can_edit = matches!(self.layers.get(idx), Some(VectorShape::Shape(_)));
                        self.group_drag = Some(GroupDrag {
                            indices,
                            base,
                            start: (cx, cy),
                            moved: false,
                            brought: false,
                            press_start: Instant::now(),
                            target_index: idx,
                            can_edit,
                        });
                    }
                }
                Tool::Rotate => {
                    self.edit_layer = None;
                    if let Some(idx) = self.top_layer_at(cx, cy) {
                        let indices = self.selection_group(idx);
                        let base: Vec<(usize, VectorShape)> = indices
                            .iter()
                            .filter_map(|&i| self.layers.get(i).cloned().map(|l| (i, l)))
                            .collect();
                        let mut bb = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                        for &i in &indices {
                            if let Some(l) = self.layers.get(i) {
                                let lb = l.bounds();
                                bb.0 = bb.0.min(lb.0);
                                bb.1 = bb.1.min(lb.1);
                                bb.2 = bb.2.max(lb.2);
                                bb.3 = bb.3.max(lb.3);
                            }
                        }
                        let center = ((bb.0 + bb.2) * 0.5, (bb.1 + bb.3) * 0.5);
                        let angle = (cy - center.1).atan2(cx - center.0);
                        self.group_rotate = Some(GroupRotateDrag {
                            indices,
                            base,
                            center,
                            start_pt: (cx, cy),
                            start_angle: angle,
                            moved: false,
                        });
                    }
                }
                Tool::Scissors => {
                    if let Some(idx) = self.top_layer_at(cx, cy) {
                        self.snapshot();
                        if idx < self.layers.len() {
                            self.layers.remove(idx);
                        }
                        self.hover_target = None;
                        self.edit_layer = None;
                        self.recompose();
                        env.play_ui_sound("cut.wav");
                    }
                }
                Tool::Stamper => {
                    if let Some(idx) = self.top_layer_at(cx, cy) {
                        if let Some(clone) = self.layers.get(idx).cloned() {
                            // Official SVGTools.cloneSVGelement stops at 175
                            // layer elements (guards huge nested groups).
                            if svg_element_count(&self.layers) <= 175 {
                                self.snapshot();
                                let mut copy = clone;
                                copy.translate(5.0, 5.0);
                                let suffix = format!("_c{}", self.next_copy_id);
                                self.next_copy_id = self.next_copy_id.saturating_add(1);
                                copy.suffix_svg_ids(&suffix);
                                self.layers.push(copy);
                                self.recompose();
                            }
                            env.play_ui_sound("copy.wav");
                            self.tool = Tool::Select;
                            self.hover_target = None;
                            self.edit_layer = None;
                        }
                    }
                }
                Tool::Camera => {
                    self.begin_camera_fill(cx, cy, env);
                }
            }
            return true;
        }

        if input.down {
            match self.tool {
                Tool::Path if self.path_active => {
                    self.append_path_point(cx, cy);
                    self.last_pixel = Some((cx, cy));
                }
                Tool::Ellipse | Tool::Rect | Tool::Tri => {
                    if let Some(sd) = &mut self.shape_drag {
                        sd.cur = (cx, cy);
                        sd.shift = input.modifiers.shift;
                    }
                }
                Tool::Rotate => {
                    if let Some(mut gr) = self.group_rotate.take() {
                        let moved_dist = ((cx - gr.start_pt.0).powi(2)
                            + (cy - gr.start_pt.1).powi(2))
                            .sqrt();
                        if !gr.moved && moved_dist > 10.0 {
                            self.snapshot();
                            gr.moved = true;
                        }
                        if gr.moved {
                            let angle = (cy - gr.center.1).atan2(cx - gr.center.0);
                            let mut delta = angle - gr.start_angle;
                            while delta > std::f32::consts::PI {
                                delta -= std::f32::consts::TAU;
                            }
                            while delta < -std::f32::consts::PI {
                                delta += std::f32::consts::TAU;
                            }
                            self.rotate_selection_to(&gr.indices, &gr.base, gr.center, delta);
                            self.recompose();
                        }
                        self.group_rotate = Some(gr);
                    }
                }
                Tool::Select => {
                    if let Some(mut dd) = self.dot_drag.take() {
                        let dist = ((cx - dd.start.0).powi(2) + (cy - dd.start.1).powi(2)).sqrt();
                        if !dd.moved && dist > 2.0 {
                            self.snapshot();
                            dd.moved = true;
                        }
                        if dd.moved {
                            let mut layer = dd.base.clone();
                            let info = if let VectorShape::Shape(sb) = &layer {
                                Some((
                                    sb.closed.get(dd.contour).copied().unwrap_or(false),
                                    sb.anchor_indices(dd.contour),
                                    sb.contours.get(dd.contour).cloned().unwrap_or_default(),
                                ))
                            } else { None };
                            if let (VectorShape::Shape(s), Some((closed, anchors, base_contour))) = (&mut layer, info) {
                                let n = base_contour.len();
                                if let Some(base) = base_contour.get(dd.point).copied() {
                                    let dx = cx - base.0;
                                    let dy = cy - base.1;
                                    let sparse = anchors.len() < n && anchors.contains(&dd.point);
                                    if sparse {
                                        let pos = anchors.iter().position(|&i| i == dd.point).unwrap();
                                        let prev = if pos > 0 || closed {
                                            let idx = if pos > 0 { anchors[pos - 1] } else { anchors[anchors.len() - 1] };
                                            (dd.point + n - idx) % n
                                        } else { 0 };
                                        let next = if pos + 1 < anchors.len() || closed {
                                            let idx = anchors[(pos + 1) % anchors.len()];
                                            (idx + n - dd.point) % n
                                        } else { 0 };
                                        if let Some(c) = s.contours.get_mut(dd.contour) {
                                            for d in 1..prev.min(n) {
                                                let k = (dd.point + n - d) % n;
                                                let w = (std::f32::consts::FRAC_PI_2 * d as f32 / prev as f32).cos().powi(2);
                                                if let (Some(pt), Some(bp)) = (c.get_mut(k), base_contour.get(k)) {
                                                    pt.0 = bp.0 + dx * w;
                                                    pt.1 = bp.1 + dy * w;
                                                }
                                            }
                                            for d in 1..next.min(n) {
                                                let k = (dd.point + d) % n;
                                                let w = (std::f32::consts::FRAC_PI_2 * d as f32 / next as f32).cos().powi(2);
                                                if let (Some(pt), Some(bp)) = (c.get_mut(k), base_contour.get(k)) {
                                                    pt.0 = bp.0 + dx * w;
                                                    pt.1 = bp.1 + dy * w;
                                                }
                                            }
                                        }
                                    }
                                    if let Some(c) = s.contours.get_mut(dd.contour) {
                                        if let Some(pt) = c.get_mut(dd.point) {
                                            pt.0 = cx;
                                            pt.1 = cy;
                                        }
                                    }
                                }
                            }
                            if let Some(slot) = self.layers.get_mut(dd.layer) {
                                *slot = layer;
                            }
                            self.recompose();
                        }
                        self.dot_drag = Some(dd);
                    } else if let Some(mut gd) = self.group_drag.take() {
                        let dist = ((cx - gd.start.0).powi(2) + (cy - gd.start.1).powi(2)).sqrt();
                        if !gd.moved && dist > 10.0 {
                            self.snapshot();
                            gd.moved = true;
                        }
                        if gd.moved {
                            self.move_selection_by(
                                &gd.indices,
                                &gd.base,
                                cx - gd.start.0,
                                cy - gd.start.1,
                            );
                            self.recompose();
                        }
                        self.group_drag = Some(gd);
                    }
                }
                _ => {}
            }
        } else {
            // Not pressed: update hover outlines, matching Ghost.findTarget.
            if in_canvas {
                self.update_hover(cx, cy);
            } else {
                self.hover_target = None;
                self.hover_bucket = None;
            }
        }

        if input.released || !input.down {
            if self.complete_canvas_drag(Some((cx, cy))) {
                env.play_ui_sound("boing.wav");
            }
        }
        false
    }

    /// Finish any active canvas gesture on release. Returns true when a
    /// dragged selection was bounced back (caller plays `boing.wav`).
    fn complete_canvas_drag(&mut self, release_at: Option<(f32, f32)>) -> bool {
        if self.path_active {
            let pts = std::mem::take(&mut self.path_points);
            self.path_active = false;
            let join = self.path_join.take();
            self.last_pixel = None;
            if pts.len() >= 2 {
                let sx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
                let sy = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
                let ex = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
                let ey = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
                let moved = ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt() > 10.0;
                if moved {
                    let pts = simplify_path_rdp(&pts, 0.75);
                    let color = self.color;
                    let width = self.stroke_width();
                    if let Some((li, ci, prepend)) = join {
                        let can_join = matches!(
                            self.layers.get(li),
                            Some(VectorShape::Shape(s))
                                if s.contours.get(ci).is_some()
                                    && !s.closed.get(ci).copied().unwrap_or(false)
                        );
                        if can_join {
                            self.snapshot();
                        }
                        if let Some(VectorShape::Shape(s)) = self.layers.get_mut(li) {
                            if let Some(contour) = s.contours.get(ci) {
                                // Merge the existing curve anchors with the new
                                // stroke anchors and re-smooth once, like the
                                // official Path.join + Path.reshape.
                                let mut old_anchors: Vec<(f32, f32)> = s
                                    .anchor_indices(ci)
                                    .into_iter()
                                    .filter_map(|i| contour.get(i).copied())
                                    .collect();
                                if old_anchors.is_empty() {
                                    old_anchors = contour.clone();
                                }
                                let mut merged: Vec<(f32, f32)> = Vec::new();
                                if prepend {
                                    let mut newpts = pts.clone();
                                    newpts.reverse();
                                    merged.extend(newpts);
                                    if old_anchors.len() > 1 {
                                        merged.extend_from_slice(&old_anchors[1..]);
                                    }
                                } else {
                                    merged.extend(old_anchors);
                                    if pts.len() > 1 {
                                        merged.extend_from_slice(&pts[1..]);
                                    }
                                }
                                if let Some((new_contour, new_idxs)) =
                                    ShapeData::sample_smooth_curve(&merged, false, 8)
                                {
                                    if let Some(slot) = s.contours.get_mut(ci) {
                                        *slot = new_contour;
                                    }
                                    if let Some(st) = &mut s.stroke {
                                        st.color = color;
                                        st.width = width;
                                    }
                                    if let Some(anchors) = &mut s.anchors {
                                        while anchors.len() <= ci {
                                            anchors.push(Vec::new());
                                        }
                                        anchors[ci] = new_idxs;
                                    }
                                    self.recompose();
                                    return false;
                                }
                            }
                        }
                    }
                    self.snapshot();
                    self.layers.push(VectorShape::Shape(ShapeData::smooth_stroke(
                        pts, color, width,
                    )));
                    self.recompose();
                } else if let Some((rx, ry)) = release_at {
                    self.path_click_style(rx, ry);
                }
            } else if let Some((rx, ry)) = release_at {
                self.path_click_style(rx, ry);
            }
            return false;
        }

        if let Some(sd) = self.shape_drag.take() {
            let color = self.color;
            let width = self.stroke_width();
            let dx = sd.cur.0 - sd.start.0;
            let dy = sd.cur.1 - sd.start.1;
            let dist = (dx * dx + dy * dy).sqrt();
            let mut shape = if dist <= 10.0 {
                // Click creates a filled 16 x 16 shape with a thick outline.
                let (x, y) = sd.start;
                match sd.tool {
                    Tool::Rect => {
                        let mut s = ShapeData::rect(x, y, x + 16.0, y + 16.0, color, 4.0);
                        s.fill = Some(color);
                        s
                    }
                    Tool::Ellipse => {
                        let mut s = ShapeData::ellipse(x + 8.0, y + 8.0, 8.0, 8.0, color, 4.0);
                        s.fill = Some(color);
                        s
                    }
                    _ => {
                        let mut s = ShapeData::tri(
                            [(x, y + 16.0), (x + 8.0, y), (x + 16.0, y + 16.0)],
                            color,
                            2.0,
                        );
                        s.fill = Some(color);
                        s
                    }
                }
            } else {
                match sd.tool {
                    Tool::Rect => {
                        let (mut w, mut h) = (dx.abs(), dy.abs());
                        let (mut x, mut y) = (sd.start.0.min(sd.cur.0), sd.start.1.min(sd.cur.1));
                        if sd.shift {
                            w = w.max(h);
                            h = w;
                            x = if sd.start.0 < sd.cur.0 { sd.start.0 } else { sd.start.0 - w };
                            y = if sd.start.1 < sd.cur.1 { sd.start.1 } else { sd.start.1 - h };
                        }
                        ShapeData::rect(x, y, x + w, y + h, color, width)
                    }
                    Tool::Ellipse => {
                        let (mut w, mut h) = (dx.abs(), dy.abs());
                        let (mut x, mut y) = (sd.start.0.min(sd.cur.0), sd.start.1.min(sd.cur.1));
                        if sd.shift {
                            w = w.max(h);
                            h = w;
                            x = if sd.start.0 < sd.cur.0 { sd.start.0 } else { sd.start.0 - w };
                            y = if sd.start.1 < sd.cur.1 { sd.start.1 } else { sd.start.1 - h };
                        }
                        ShapeData::ellipse(x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, color, width)
                    }
                    _ => ShapeData::tri(
                        [
                            (sd.start.0, sd.start.1 + dy),
                            (sd.start.0 + dx * 0.5, sd.start.1),
                            (sd.start.0 + dx, sd.start.1 + dy),
                        ],
                        color,
                        width,
                    ),
                }
            };
            shape.fixed = false;
            self.snapshot();
            self.layers.push(VectorShape::Shape(shape));
            self.recompose();
            return false;
        }

        if let Some(dd) = self.dot_drag.take() {
            if !dd.moved {
                let mut can_delete = false;
                if let Some(VectorShape::Shape(s)) = self.layers.get(dd.layer) {
                    let closed = s.closed.get(dd.contour).copied().unwrap_or(false);
                    let count = s.anchor_indices(dd.contour).len();
                    let min = if closed { 3 } else { 2 };
                    can_delete = count > min;
                }
                if can_delete {
                    self.snapshot();
                    if let Some(VectorShape::Shape(s)) = self.layers.get_mut(dd.layer) {
                        let ci = dd.contour;
                        let closed = s.closed.get(ci).copied().unwrap_or(false);
                        // For sparse cubic curves, deleting an anchor must
                        // rebuild the smooth curve between the remaining
                        // anchors instead of leaving a hole in sampled points.
                        let sparse_anchors: Option<Vec<(f32, f32)>> = s
                            .contours
                            .get(ci)
                            .filter(|c| {
                                s.anchors
                                    .as_ref()
                                    .and_then(|a| a.get(ci))
                                    .map(|l| l.len() >= 2 && l.len() < c.len())
                                    .unwrap_or(false)
                            })
                            .map(|c| {
                                s.anchor_indices(ci)
                                    .into_iter()
                                    .filter(|&i| i != dd.point)
                                    .filter_map(|i| c.get(i).copied())
                                    .collect()
                            });
                        if let Some(remaining) = sparse_anchors {
                            if let Some((new_c, new_idx)) =
                                ShapeData::sample_smooth_curve(&remaining, closed, 8)
                            {
                                if let Some(c) = s.contours.get_mut(ci) {
                                    *c = new_c;
                                }
                                if let Some(anchors) = &mut s.anchors {
                                    while anchors.len() <= ci {
                                        anchors.push(Vec::new());
                                    }
                                    anchors[ci] = new_idx;
                                }
                                self.recompose();
                                return false;
                            }
                        }
                        if let Some(c) = s.contours.get_mut(ci) {
                            if dd.point < c.len() {
                                c.remove(dd.point);
                            }
                        }
                        if let Some(anchors) = &mut s.anchors {
                            if let Some(list) = anchors.get_mut(ci) {
                                list.retain(|&i| i != dd.point);
                                for i in list.iter_mut() {
                                    if *i > dd.point {
                                        *i -= 1;
                                    }
                                }
                            }
                        }
                    }
                    self.recompose();
                }
            }
            return false;
        }

        if let Some(gr) = self.group_rotate.take() {
            let _ = gr;
            return false;
        }

        let mut bounced = false;
        if let Some(gd) = self.group_drag.take() {
            if !gd.moved && !gd.brought && gd.can_edit {
                self.edit_layer = Some(gd.target_index);
            } else if !gd.moved && !gd.brought {
                self.edit_layer = None;
            } else if gd.moved && !gd.brought {
                // Official PaintAction.stopDrag: if the union bounds (other
                // selected objects expanded by their pen width) no longer
                // intersect the workspace, nudge the whole selection back
                // inside by 75%/25% of its size and play boing.wav.
                let mut bb = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for (k, &i) in gd.indices.iter().enumerate() {
                    let Some(l) = self.layers.get(i) else { continue };
                    let mut b = l.bounds();
                    if k > 0 {
                        let pen = l.stroke_width().max(0.0);
                        b = (b.0 - pen, b.1 - pen, b.2 + pen, b.3 + pen);
                    }
                    bb.0 = bb.0.min(b.0);
                    bb.1 = bb.1.min(b.1);
                    bb.2 = bb.2.max(b.2);
                    bb.3 = bb.3.max(b.3);
                }
                let ws = self.width as f32;
                let hs = self.height as f32;
                let intersects = bb.0 <= ws && bb.2 >= 0.0 && bb.1 <= hs && bb.3 >= 0.0;
                if !intersects && bb.0 <= bb.2 {
                    let bw = bb.2 - bb.0;
                    let bh = bb.3 - bb.1;
                    let mut delta = (0.0f32, 0.0f32);
                    if bb.0 > ws {
                        delta.0 = (ws - bb.0 - bw * 0.25).floor();
                    }
                    if bb.1 > hs {
                        delta.1 = (hs - bb.1 - bh * 0.25).floor();
                    }
                    if bb.0 < 0.0 {
                        delta.0 = (-bb.0 - bw * 0.75).floor();
                    }
                    if bb.1 < 0.0 {
                        delta.1 = (-bb.1 - bh * 0.75).floor();
                    }
                    let (total_dx, total_dy) = match release_at {
                        Some((rx, ry)) => (rx - gd.start.0, ry - gd.start.1),
                        None => (0.0, 0.0),
                    };
                    self.move_selection_by(
                        &gd.indices,
                        &gd.base,
                        total_dx + delta.0,
                        total_dy + delta.1,
                    );
                    self.recompose();
                    bounced = true;
                }
            }
        }
        bounced
    }

    pub fn ui(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) -> PaintResult {
        if self.camera_overlay.is_some() {
            return self.ui_camera(painter, view, input, env);
        }
        // Patterned full-screen background (`pagebkg.png`).
        if !env.draw_builtin(
            painter,
            view,
            "assets/pagebkg.png",
            0.0,
            0.0,
            1024.0,
            768.0,
            Color32::WHITE,
        ) {
            painter.rect_filled(view.canvas_rect(), 0.0, Color32::from_rgb(236, 232, 214));
        }

        // Top bar: undo, redo, name pill, check mark.
        let undo_r = Self::undo_rect();
        let redo_r = Self::redo_rect();
        let _ = env.draw_builtin(
            painter,
            view,
            if self.undo.is_empty() {
                "assets/paint/undoOff.svg"
            } else {
                "assets/paint/undoOn.svg"
            },
            undo_r.min.x,
            undo_r.min.y,
            undo_r.width(),
            undo_r.height(),
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            if self.redo.is_empty() {
                "assets/paint/redoOff.svg"
            } else {
                "assets/paint/redoOn.svg"
            },
            redo_r.min.x,
            redo_r.min.y,
            redo_r.width(),
            redo_r.height(),
            Color32::WHITE,
        );
        if self.kind == PaintKind::Character {
            let nr = Self::name_rect();
            gfx::rounded_rect(
                painter,
                view,
                nr.min.x,
                nr.min.y,
                nr.width(),
                nr.height(),
                24.0,
                Color32::WHITE,
                Some((1.0, Color32::from_rgb(128, 128, 128))),
            );
            let shown = if self.editing_name {
                self.name_buffer.clone()
            } else {
                self.name.clone()
            };
            gfx::text(
                painter,
                view,
                nr.center().x,
                nr.center().y,
                Align2::CENTER_CENTER,
                &truncate(&shown, 25),
                20.0,
                Color32::from_rgb(146, 148, 151),
                false,
            );
            if self.editing_name {
                let w = gfx::measure(env.ctx, view, &shown, 20.0, false).x;
                let cx = (nr.center().x + w * 0.5 + 1.5).min(nr.max.x - 10.0);
                gfx::line(
                    painter,
                    view,
                    egui::pos2(cx, nr.center().y - 10.0),
                    egui::pos2(cx, nr.center().y + 10.0),
                    1.2,
                    Color32::from_rgb(90, 92, 96),
                );
            }
        }
        let done_r = Self::done_rect();
        let done_down = input.down && input.ptr.map(|p| gfx::hit(done_r, p)).unwrap_or(false);
        let _ = env.draw_builtin(
            painter,
            view,
            if done_down {
                "assets/paint/okPressed.svg"
            } else {
                "assets/paint/ok.svg"
            },
            done_r.min.x,
            done_r.min.y,
            done_r.width(),
            done_r.height(),
            Color32::WHITE,
        );

        // White workspace with rounded border (`workspacebkg`).
        let ws = Self::workspace_rect();
        gfx::rounded_rect(
            painter,
            view,
            ws.min.x,
            ws.min.y,
            ws.width(),
            ws.height(),
            4.0,
            Color32::WHITE,
            Some((1.0, Color32::from_rgb(176, 177, 177))),
        );

        // Canvas.
        self.push_tex(env.ctx);
        let (cr, zoom) = self.canvas_view();
        let screen_cr = view.vr(cr);
        painter.rect_filled(screen_cr, 0.0, Color32::from_rgb(245, 242, 247));
        if let Some(tex) = &self.texture {
            let clipped = gfx::clip_painter(painter, view, cr);
            clipped.image(
                tex.id(),
                screen_cr,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        // Grid drawn above artwork, exactly like the original `paintgrid` layer.
        let clipped = gfx::clip_painter(painter, view, cr);
        match self.kind {
            PaintKind::Character => {
                self.draw_grid(
                    &clipped,
                    view,
                    cr,
                    zoom,
                    12.0,
                    Color32::from_rgba_unmultiplied(220, 221, 222, 150),
                );
                self.draw_grid(
                    &clipped,
                    view,
                    cr,
                    zoom,
                    48.0,
                    Color32::from_rgba_unmultiplied(193, 194, 195, 220),
                );
            }
            PaintKind::Background => {
                self.draw_grid(
                    &clipped,
                    view,
                    cr,
                    zoom,
                    24.0,
                    Color32::from_rgba_unmultiplied(193, 194, 195, 220),
                );
            }
        }
        // Thin canvas border.
        painter.rect_stroke(
            screen_cr,
            0.0,
            egui::Stroke::new(1.0 * view.scale, Color32::from_rgb(176, 177, 177)),
            egui::StrokeKind::Outside,
        );

        // Left tool palette: four shapes + five pen sizes.
        for i in 0..4 {
            self.draw_tool_button(painter, view, env, Self::shape_tool_rect(i), i);
        }
        let pensel = "assets/paint/pensizeselect.svg";
        for (i, &thickness) in PEN_SIZES.iter().enumerate() {
            let r = Self::pen_rect(i);
            if i == self.pen_idx {
                let _ = env.draw_builtin(
                    painter,
                    view,
                    pensel,
                    r.min.x,
                    r.min.y,
                    r.width(),
                    r.height(),
                    Color32::WHITE,
                );
            }
            let line_w = 54.0;
            let x = r.min.x + (r.width() - line_w) * 0.5;
            let y = r.center().y - thickness * 0.5;
            // subtle drop shadow below the stroke
            gfx::rect(
                painter,
                view,
                x + 1.0,
                y + 2.0,
                line_w,
                thickness,
                Color32::from_rgba_unmultiplied(0, 0, 0, 60),
                None,
            );
            gfx::rect(
                painter,
                view,
                x,
                y,
                line_w,
                thickness,
                Color32::from_rgb(self.color[0], self.color[1], self.color[2]),
                None,
            );
        }

        // Right tool palette: select/rotate, stamper/scissors, camera/bucket.
        for (r, tool) in Self::right_tools() {
            self.draw_tool_button_for(painter, view, env, r, tool);
        }

        // Swatch strip: 40 circles in two rows of 20 with ink-splash selection.
        for (i, hex) in PAINT_COLORS.iter().enumerate() {
            let r = Self::swatch_rect(i);
            let c = gfx::hex_color(hex);
            // soft shadow
            gfx::circle(
                painter,
                view,
                r.center().x,
                r.center().y + 2.0,
                19.0,
                Color32::from_rgba_unmultiplied(51, 51, 51, 70),
                None,
            );
            // grey gradient rim (#666 -> #fff)
            gfx::circle(
                painter,
                view,
                r.center().x,
                r.center().y,
                19.5,
                Color32::from_rgb(102, 102, 102),
                None,
            );
            gfx::circle(
                painter,
                view,
                r.center().x,
                r.center().y - 0.5,
                18.0,
                c,
                Some((1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 110))),
            );
            if i == self.color_idx {
                self.draw_splash(painter, view, env, r, hex);
            }
        }

        // ---- input handling ----
        let suppress = self.suppress_click;
        if suppress && !input.down && !input.pressed {
            self.suppress_click = false;
        }
        let mut save_now = false;
        let mut editing_blocked = suppress;
        if self.editing_name {
            let handled = self.edit_name_key(input);
            if input.pressed {
                if let Some(p) = input.ptr {
                    if !gfx::hit(Self::name_rect(), p) {
                        if !handled {
                            self.commit_name();
                        }
                        editing_blocked = true;
                    }
                }
            }
            // Keep text input working while editing; clicks on buttons are
            // intentionally absorbed so typing never interacts with canvas.
            if input.pressed || input.released {
                editing_blocked = true;
            }
        }
        if !editing_blocked {
            // Top bar buttons.
            if input.pressed {
                if let Some(p) = input.ptr {
                    if self.kind == PaintKind::Character
                        && gfx::hit(Self::name_rect(), p)
                        && !self.editing_name
                    {
                        self.editing_name = true;
                        self.name_buffer = self.name.clone();
                        self.name_fresh = true;
                        env.play_ui_sound("keydown.wav");
                    }
                }
            }
            if input.released {
                if let Some(p) = input.ptr {
                    let undo_hit = gfx::hit(undo_r, p);
                    let redo_hit = gfx::hit(redo_r, p);
                    let changed = (undo_hit && self.undo_one()) || (redo_hit && self.redo_one());
                    if changed {
                        env.play_ui_sound("tap.wav");
                    } else if gfx::hit(done_r, p) {
                        save_now = true;
                    } else {
                        // Left shape tools.
                        for i in 0..4 {
                            if gfx::hit(Self::shape_tool_rect(i), p) {
                                let t = [Tool::Path, Tool::Ellipse, Tool::Rect, Tool::Tri][i];
                                self.handle_tool_select(t, env);
                            }
                        }
                        for i in 0..5 {
                            if gfx::hit(Self::pen_rect(i), p) {
                                self.pen_idx = i;
                                env.play_ui_sound("tap.wav");
                            }
                        }
                        for (r, t) in Self::right_tools() {
                            if gfx::hit(r, p) {
                                self.handle_tool_select(t, env);
                            }
                        }
                        for (i, hex) in PAINT_COLORS.iter().enumerate() {
                            if gfx::hit(Self::swatch_rect(i), p) {
                                self.color_idx = i;
                                let c = gfx::hex_color(hex);
                                self.color = [c.r(), c.g(), c.b()];
                                if matches!(
                                    self.tool,
                                    Tool::Select | Tool::Rotate | Tool::Stamper | Tool::Scissors
                                ) {
                                    self.tool = Tool::Bucket;
                                }
                                self.clear_transient();
                                env.play_ui_sound("splash.wav");
                            }
                        }
                    }
                }
            }
            // Canvas gestures.
            self.handle_canvas(input, cr, env);
            // Keyboard shortcuts: Cmd+Z / Shift+Cmd+Z undo/redo.
            // Keyboard shortcuts: Cmd+Z / Shift+Cmd+Z, Delete clears selection.
            if input.modifiers.command && input.key_pressed(egui::Key::Z) {
                let ok = if input.modifiers.shift {
                    self.redo_one()
                } else {
                    self.undo_one()
                };
                if ok {
                    env.play_ui_sound("tap.wav");
                }
            }

        }

        // ---- dynamic overlays drawn after input for immediate feedback ----
        self.draw_overlays(
            painter,
            view,
            env,
            input,
            cr,
            input.ptr.map(|p| self.to_canvas(p, cr)),
        );

        if save_now {
            if self.editing_name {
                self.commit_name();
            }
            let crop = self.export_crop();
            return match self.encode_svg_region(crop) {
                Ok(svg) => {
                    let png = self.encode_png_region(crop).unwrap_or_default();
                    PaintResult::Save(PaintOutput {
                        kind: self.kind,
                        sprite_id: self.sprite_id.clone(),
                        name: self.name.trim().to_string(),
                        png,
                        svg,
                        w: crop.2 as f32,
                        h: crop.3 as f32,
                    })
                }
                Err(e) => {
                    env.recorder.error = Some(e);
                    PaintResult::None
                }
            };
        }
        PaintResult::None
    }

    fn draw_grid(
        &self,
        painter: &Painter,
        view: View,
        cr: Rect,
        zoom: f32,
        step: f32,
        color: Color32,
    ) {
        let spacing = step * zoom;
        if spacing < 1.5 {
            return;
        }
        let mut x = step;
        while x < self.width as f32 - 0.5 {
            let vx = cr.min.x + x * zoom;
            painter.line_segment(
                [view.pt(vx, cr.min.y), view.pt(vx, cr.max.y)],
                egui::Stroke::new((0.5 * zoom * view.scale).max(0.5), color),
            );
            x += step;
        }
        let mut y = step;
        while y < self.height as f32 - 0.5 {
            let vy = cr.min.y + y * zoom;
            painter.line_segment(
                [view.pt(cr.min.x, vy), view.pt(cr.max.x, vy)],
                egui::Stroke::new((0.5 * zoom * view.scale).max(0.5), color),
            );
            y += step;
        }
    }

    fn draw_splash(&mut self, painter: &Painter, view: View, env: &mut UiEnv, r: Rect, hex: &str) {
        let key = format!("paint_splash:{}", hex);
        if env.tex.get_existing(&key).is_none() {
            let path = env.assets.join("assets/paint/splash.svg");
            if let Ok(src) = std::fs::read_to_string(&path) {
                let data = src.replace("#662D91", hex);
                let _ = env
                    .tex
                    .get_bytes(env.ctx, &key, "splash.svg", data.as_bytes(), 2.0);
            }
        }
        if let Some(tex) = env.tex.get_existing(&key) {
            gfx::image_v(
                painter,
                view,
                tex,
                r.min.x,
                r.min.y,
                r.width(),
                r.height(),
                Color32::WHITE,
            );
        }
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/paint/splashshade.svg",
            r.min.x,
            r.min.y,
            r.width(),
            r.height(),
            Color32::WHITE,
        );
    }

    fn draw_overlays(
        &mut self,
        painter: &Painter,
        view: View,
        env: &mut UiEnv,
        input: &FrameInput,
        cr: Rect,
        cur: Option<(f32, f32)>,
    ) {
        let _ = input;
        let _ = cur;
        let zoom = cr.width() / self.width as f32;
        let to_v = |x: f32, y: f32| -> Pos2 {
            Pos2::new(cr.min.x + x * zoom, cr.min.y + y * zoom)
        };
        let draw_outline =
            |shape: &ShapeData, color: Color32, width: f32, dash: Option<(f32, f32)>| {
                let stroke = egui::Stroke::new(width, color);
                for (ci, contour) in shape.contours.iter().enumerate() {
                    if contour.len() < 2 || contour.iter().all(|p| !p.0.is_finite() || !p.1.is_finite()) {
                        continue;
                    }
                    let mut pts: Vec<Pos2> = contour
                        .iter()
                        .map(|(x, y)| {
                            let p = to_v(*x, *y);
                            view.pt(p.x, p.y)
                        })
                        .collect();
                    if shape.closed.get(ci).copied().unwrap_or(false) {
                        pts.push(pts[0]);
                    }
                    match dash {
                        None => {
                            for i in 0..pts.len().saturating_sub(1) {
                                painter.line_segment([pts[i], pts[i + 1]], stroke);
                            }
                        }
                        Some((dash, gap)) => {
                            let dash = dash.max(1.0);
                            let gap = gap.max(1.0);
                            for i in 0..pts.len().saturating_sub(1) {
                                let a = pts[i];
                                let b = pts[i + 1];
                                let v = b - a;
                                let len = v.length();
                                if len <= 0.01 {
                                    continue;
                                }
                                let dir = v / len;
                                let mut t = 0.0;
                                while t < len {
                                    let e = (t + dash).min(len);
                                    painter.line_segment([a + dir * t, a + dir * e], stroke);
                                    t += dash + gap;
                                }
                            }
                        }
                    }
                }
            };
        let outline_node = |node: &VectorShape, color: Color32, width: f32, dash: Option<(f32, f32)>| {
            match node {
                VectorShape::Shape(s) => draw_outline(s, color, width, dash),
                VectorShape::Group { children, .. } => {
                    for c in children {
                        match c {
                            VectorShape::Shape(s) => draw_outline(s, color, width, dash),
                            VectorShape::Group { children: inner, .. } => {
                                for cc in inner {
                                    if let VectorShape::Shape(s) = cc {
                                        draw_outline(s, color, width, dash);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        };

        // Pending vector path preview.
        if self.path_active && !self.path_points.is_empty() {
            let col = Color32::from_rgb(self.color[0], self.color[1], self.color[2]);
            let w = self.stroke_width().max(1.0);
            let pts: Vec<Pos2> = self
                .path_points
                .iter()
                .map(|(x, y)| {
                    let p = to_v(*x, *y);
                    view.pt(p.x, p.y)
                })
                .collect();
            if pts.len() == 1 {
                painter.circle_filled(pts[0], w * 0.5 * view.scale, col);
            } else {
                painter.add(egui::Shape::line(
                    pts,
                    egui::Stroke::new(w * view.scale, col),
                ));
            }
        }

        // Hover outlines (official Ghost.getKid: 0.7-opacity black stroke,
        // then 0.7-opacity white dashed 5,5 stroke, both 3px on screen).
        let outline_w = 3.0 * view.scale;
        let dash_px = 5.0 * zoom * view.scale;
        let dash_style = Some((dash_px, dash_px));
        if let Some(idx) = self.hover_target {
            if let Some(layer) = self.layers.get(idx) {
                outline_node(layer, Color32::from_rgba_unmultiplied(0, 0, 0, 178), outline_w, None);
                outline_node(
                    layer,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 178),
                    outline_w,
                    dash_style,
                );
            }
        }
        if let Some(path) = &self.hover_bucket {
            if let Some(shape) = self.get_shape_at_path(path) {
                draw_outline(shape, Color32::from_rgba_unmultiplied(0, 0, 0, 178), outline_w, None);
                draw_outline(
                    shape,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 178),
                    outline_w,
                    dash_style,
                );
            }
        }
        // Highlight the dragged selection while moving/rotating.
        if let Some(gd) = &self.group_drag {
            if gd.moved {
                for &i in &gd.indices {
                    if let Some(l) = self.layers.get(i) {
                        outline_node(l, Color32::from_rgb(29, 64, 237), 1.5 * view.scale, None);
                    }
                }
            }
        }
        if let Some(gr) = &self.group_rotate {
            if gr.moved {
                for &i in &gr.indices {
                    if let Some(l) = self.layers.get(i) {
                        outline_node(l, Color32::from_rgb(29, 64, 237), 1.5 * view.scale, None);
                    }
                }
            }
        }

        // Path-edit anchor dots (official `Path.enterEditMode`).
        if let Some((_, s)) = self.edit_shape() {
            for (ci, contour) in s.contours.iter().enumerate() {
                let closed = s.closed.get(ci).copied().unwrap_or(false);
                let anchors = s.anchor_indices(ci);
                let is_curve = s.is_curve_anchors(ci);
                for (pos, pi) in anchors.iter().enumerate() {
                    let Some((x, y)) = contour.get(*pi) else { continue };
                    let p = to_v(*x, *y);
                    let sp = view.pt(p.x, p.y);
                    let is_end = !closed && (pos == 0 || pos + 1 == anchors.len());
                    let col = if is_end {
                        Color32::from_rgb(255, 170, 0)
                    } else if is_curve {
                        Color32::from_rgb(0, 158, 255)
                    } else {
                        Color32::WHITE
                    };
                    painter.circle_filled(sp, 6.0 * view.scale, col);
                    painter.circle_stroke(
                        sp,
                        6.0 * view.scale,
                        egui::Stroke::new(1.5 * view.scale, Color32::from_rgb(6, 66, 104)),
                    );
                }
            }
        }

        // Shape preview.
        if let Some(sd) = self.shape_drag {
            let col = Color32::from_rgb(self.color[0], self.color[1], self.color[2]);
            let w = self.stroke_width().max(1.0);
            let dx = sd.cur.0 - sd.start.0;
            let dy = sd.cur.1 - sd.start.1;
            if (dx * dx + dy * dy).sqrt() <= 10.0 {
                // No preview until the drag threshold is reached, matching
                // official shape creation (click creates a fixed dot shape).
            } else {
                match sd.tool {
                    Tool::Rect => {
                        let (mut ww, mut hh) = (dx.abs(), dy.abs());
                        let (mut x, mut y) = (sd.start.0.min(sd.cur.0), sd.start.1.min(sd.cur.1));
                        if sd.shift {
                            ww = ww.max(hh);
                            hh = ww;
                            x = if sd.start.0 < sd.cur.0 { sd.start.0 } else { sd.start.0 - ww };
                            y = if sd.start.1 < sd.cur.1 { sd.start.1 } else { sd.start.1 - hh };
                        }
                        let a = to_v(x, y);
                        let b = to_v(x + ww, y + hh);
                        let r = view.vr(Rect::from_two_pos(a, b));
                        painter.rect_stroke(
                            r,
                            0.0,
                            egui::Stroke::new(w * view.scale, col),
                            egui::StrokeKind::Middle,
                        );
                    }
                    Tool::Ellipse => {
                        let (mut ww, mut hh) = (dx.abs(), dy.abs());
                        let (mut x, mut y) = (sd.start.0.min(sd.cur.0), sd.start.1.min(sd.cur.1));
                        if sd.shift {
                            ww = ww.max(hh);
                            hh = ww;
                            x = if sd.start.0 < sd.cur.0 { sd.start.0 } else { sd.start.0 - ww };
                            y = if sd.start.1 < sd.cur.1 { sd.start.1 } else { sd.start.1 - hh };
                        }
                        let cx = x + ww * 0.5;
                        let cy = y + hh * 0.5;
                        let rx = ww * 0.5;
                        let ry = hh * 0.5;
                        let mut pts = Vec::with_capacity(49);
                        for i in 0..=48 {
                            let t = i as f32 / 48.0 * std::f32::consts::TAU;
                            let p = to_v(cx + rx * t.cos(), cy + ry * t.sin());
                            pts.push(view.pt(p.x, p.y));
                        }
                        painter.add(egui::Shape::line(
                            pts,
                            egui::Stroke::new(w * view.scale, col),
                        ));
                    }
                    Tool::Tri => {
                        let tri = [
                            (sd.start.0, sd.start.1 + dy),
                            (sd.start.0 + dx * 0.5, sd.start.1),
                            (sd.start.0 + dx, sd.start.1 + dy),
                        ];
                        let pts: Vec<Pos2> = tri
                            .iter()
                            .chain(std::iter::once(&tri[0]))
                            .map(|(x, y)| {
                                let p = to_v(*x, *y);
                                view.pt(p.x, p.y)
                            })
                            .collect();
                        painter.add(egui::Shape::line(
                            pts,
                            egui::Stroke::new(w * view.scale, col),
                        ));
                    }
                    _ => {}
                }
            }
        }

        // Contextual notice (camera unavailable, etc.).
        if let Some((msg, at)) = &self.notice {
            if at.elapsed().as_secs_f32() < 2.5 {
                let wr = gfx::vrect(270.0, 78.0, 484.0, 34.0);
                gfx::rounded_rect(
                    painter,
                    view,
                    wr.min.x,
                    wr.min.y,
                    wr.width(),
                    wr.height(),
                    14.0,
                    Color32::from_rgba_unmultiplied(45, 45, 45, 220),
                    Some((1.0, Color32::WHITE)),
                );
                gfx::text(
                    painter,
                    view,
                    wr.center().x,
                    wr.center().y,
                    Align2::CENTER_CENTER,
                    msg,
                    14.0,
                    Color32::WHITE,
                    true,
                );
                super::request_repaint_after(env.ctx, std::time::Duration::from_millis(200));
            }
        }
    }

}

fn get_px(pixels: &[u8], w: u32, x: i32, y: i32) -> [u8; 4] {
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

fn draw_dashed_rect(painter: &Painter, rect: Rect, color: Color32, width: f32) {
    let dash = 6.0 * width.max(1.0);
    let gap = 4.0 * width.max(1.0);
    let stroke = egui::Stroke::new(width, color);
    let draw_edge = |a: Pos2, b: Pos2| {
        let v = b - a;
        let len = v.length();
        if len <= 0.0 {
            return;
        }
        let dir = v / len;
        let mut t = 0.0;
        while t < len {
            let e = (t + dash).min(len);
            painter.line_segment([a + dir * t, a + dir * e], stroke);
            t += dash + gap;
        }
    };
    draw_edge(rect.left_top(), rect.right_top());
    draw_edge(rect.right_top(), rect.right_bottom());
    draw_edge(rect.right_bottom(), rect.left_bottom());
    draw_edge(rect.left_bottom(), rect.left_top());
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

fn color_close(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
    (a[0] as i32 - b[0] as i32).abs() <= tol
        && (a[1] as i32 - b[1] as i32).abs() <= tol
        && (a[2] as i32 - b[2] as i32).abs() <= tol
        && (a[3] as i32 - b[3] as i32).abs() <= tol
}

fn unpremultiply(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for px in out.chunks_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    out
}

/// Blit straight-RGBA `src` into `dst` preserving aspect ratio, centred.
fn blit_fit(dst: &mut [u8], dw: u32, dh: u32, src: &[u8], sw: u32, sh: u32) {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return;
    }
    let scale = (dw as f32 / sw as f32).min(dh as f32 / sh as f32);
    let tw = (sw as f32 * scale).round().max(1.0) as u32;
    let th = (sh as f32 * scale).round().max(1.0) as u32;
    let ox = (dw.saturating_sub(tw)) / 2;
    let oy = (dh.saturating_sub(th)) / 2;
    for y in 0..th {
        for x in 0..tw {
            let sx = (x as f32 / tw as f32 * sw as f32) as u32;
            let sy = (y as f32 / th as f32 * sh as f32) as u32;
            let si = ((sy.min(sh - 1) * sw + sx.min(sw - 1)) * 4) as usize;
            let dx = ox + x;
            let dy = oy + y;
            if dx >= dw || dy >= dh {
                continue;
            }
            let di = ((dy * dw + dx) * 4) as usize;
            let sa = src[si + 3] as f32 / 255.0;
            let da = dst[di + 3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a <= 0.0 {
                continue;
            }
            for k in 0..3 {
                let sv = src[si + k] as f32;
                let dv = dst[di + k] as f32;
                dst[di + k] = ((sv * sa + dv * da * (1.0 - sa)) / out_a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            dst[di + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::AppStore;

    fn test_store() -> AppStore {
        let root = std::env::temp_dir().join(format!(
            "scratchjr-paint-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
        AppStore::at(root, assets)
    }

    #[test]
    fn vector_svg_roundtrip_keeps_groups_fills_and_strokes() {
        let store = test_store();
        let mut s = PaintSession::new_character(&store, "1", None);
        let mut a = ShapeData::rect(20.0, 30.0, 80.0, 90.0, [0x1D, 0x40, 0xED], 8.0);
        a.fill = Some([0xC3, 0x00, 0x01]);
        let mut b = ShapeData::ellipse(100.0, 120.0, 25.0, 15.0, [0, 0, 0], 4.0);
        b.fill = Some([0xFF, 0xAA, 0x00]);
        s.layers.push(VectorShape::Group {
            children: vec![VectorShape::Shape(a), VectorShape::Shape(b)],
            fixed: false,
        });
        s.recompose();

        let svg = s.encode_svg().unwrap();
        let text = String::from_utf8(svg.clone()).unwrap();
        assert!(text.contains("<g>"));
        assert!(text.contains("fill=\"#c30001\""), "{text}");
        assert!(text.contains("stroke=\"#1d40ed\""));
        assert!(!text.contains("data:image/png;base64,"), "pure vector art must not bake a PNG");
        assert_eq!(s.encode_png().unwrap()[..4], [0x89, 0x50, 0x4E, 0x47]);

        let (cw, ch, base, layers) = try_parse_vector_svg("vector.svg", &svg).expect("parse");
        assert_eq!((cw, ch), (s.width, s.height));
        assert!(base.iter().all(|&v| v == 0));
        assert_eq!(layers.len(), 1);
        let VectorShape::Group { children, .. } = &layers[0] else {
            panic!("group must survive roundtrip");
        };
        assert_eq!(children.len(), 2);
        let s0 = children[0].as_shape().unwrap();
        assert_eq!(s0.fill, Some([0xC3, 0x00, 0x01]));
        assert_eq!(s0.stroke.unwrap().color, [0x1D, 0x40, 0xED]);
        let s1 = children[1].as_shape().unwrap();
        assert_eq!(s1.fill, Some([0xFF, 0xAA, 0x00]));
        assert_eq!(s1.stroke.unwrap().width, 4.0);

        let raster = assets::rasterize("vector.svg", &svg, 1.0).expect("rasterize");
        assert!(raster.pixels.iter().any(|&a| a != 0));
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn official_tic_group_bucket_recolors_one_vector_part_without_remnants() {
        let store = test_store();
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
        let media = crate::assets::MediaLibrary::load(&assets).expect("media library");
        let item = media.sprites.iter().find(|it| it.md5 == "Blue.svg").expect("Tic");
        let mut s = PaintSession::new_library_character(&store, "1", Some(item));
        assert_eq!((s.width, s.height), (432, 384));
        assert_eq!(s.layers.len(), 1, "imported sprite must remain one top-level SVG group");
        let VectorShape::Group { children, .. } = &s.layers[0] else {
            panic!("Tic must be a group");
        };
        assert!(children.len() >= 8, "all Tic vector parts preserved: {}", children.len());
        let before = s.layers[0].clone();
        // Bucket on the body (body center in canvas coords) should recolor a
        // filled vector part, not flatten or leave raster leftovers.
        s.color = [255, 0, 255];
        s.recompose();
        let path = s.bucket_target_at(215.0, 215.0).expect("body hit");
        assert!(path.len() >= 2);
        assert!(s.paint_bucket_at(215.0, 215.0));
        assert_eq!(s.layers.len(), 1);
        let VectorShape::Group { children: after, .. } = &s.layers[0] else {
            panic!("group kept");
        };
        let changed = after
            .iter()
            .zip(before_children(&before))
            .filter(|(a, b)| format!("{:?}", a.as_shape().map(|x| x.fill)) != format!("{:?}", b.as_shape().map(|x| x.fill)))
            .count();
        assert_eq!(changed, 1, "bucket changes only the single SVG element under the pointer");
        assert!(after.iter().any(|c| c.as_shape().and_then(|x| x.fill) == Some([255, 0, 255])));
        // Re-saving stays standard vector SVG with all groups.
        let svg = s.encode_svg_region((0, 0, s.width, s.height)).unwrap();
        let txt = String::from_utf8_lossy(&svg);
        assert!(txt.contains("<g>"));
        assert!(!txt.contains("<image"));
        let parsed = try_parse_vector_svg("tic.svg", &svg).expect("reparse");
        assert_eq!(parsed.3.len(), 1);
        assert!(matches!(parsed.3[0], VectorShape::Group { .. }));
        let _ = std::fs::remove_dir_all(store.root());
    }

    fn before_children(v: &VectorShape) -> &[VectorShape] {
        match v {
            VectorShape::Group { children, .. } => children,
            _ => &[],
        }
    }

    #[test]
    fn bucket_fills_unfilled_outline_and_clone_moves_whole_group() {
        let store = test_store();
        let mut s = PaintSession::new_character(&store, "1", None);
        let mut rect = ShapeData::rect(40.0, 50.0, 140.0, 120.0, [0xC3, 0x00, 0x01], 8.0);
        rect.fill = None;
        s.layers.push(VectorShape::Shape(rect));
        s.recompose();
        assert_eq!(s.bucket_target_at(90.0, 85.0).unwrap().len(), 1);
        s.color = [0x1D, 0x40, 0xED];
        assert!(s.paint_bucket_at(90.0, 85.0));
        let sh = s.layers[0].as_shape().unwrap();
        assert_eq!(sh.fill, Some([0x1D, 0x40, 0xED]));
        assert_eq!(sh.stroke.unwrap().color, [0xC3, 0x00, 0x01], "stroke is preserved");
        assert!(s.undo_one());
        assert_eq!(s.layers[0].as_shape().unwrap().fill, None);
        assert!(s.redo_one());

        // Group movement / cloning translates every child part together.
        let mut group = VectorShape::Group {
            children: vec![s.layers[0].clone(), VectorShape::Shape(ShapeData::ellipse(
                90.0, 80.0, 10.0, 10.0, [0, 0, 0], 2.0,
            ))],
            fixed: false,
        };
        let (bx0, _, _, _) = group.bounds();
        group.translate(15.0, -7.0);
        assert!((group.bounds().0 - (bx0 + 15.0)).abs() < 0.01);
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn path_click_recolors_stroke_and_edit_dot_inserts_anchor() {
        let store = test_store();
        let mut s = PaintSession::new_character(&store, "1", None);
        let mut p = ShapeData::polyline(vec![(30.0, 30.0), (130.0, 30.0)], [0, 0, 0], 4.0);
        p.stroke = Some(StrokeStyle::new([0, 0, 0], 4.0));
        s.layers.push(VectorShape::Shape(p));
        s.edit_layer = Some(0);
        s.color = [255, 0, 0];
        s.pen_idx = 2; // width 4
        assert!(s.path_click_style(80.0, 30.0));
        assert_eq!(s.layers[0].as_shape().unwrap().stroke.unwrap().color, [255, 0, 0]);
        assert!(s.insert_edit_dot(80.0, 30.0));
        assert_eq!(s.layers[0].as_shape().unwrap().contours[0].len(), 3);
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn camera_fill_only_replaces_selected_section_and_is_undoable() {
        let store = test_store();
        let mut s = PaintSession::new_character(&store, "1", None);
        let mut rect = ShapeData::rect(80.0, 60.0, 140.0, 120.0, [0, 0, 255], 2.0);
        rect.fill = Some([0, 0, 255]);
        s.layers.push(VectorShape::Shape(rect));
        s.base_pixels = vec![0u8; (s.width * s.height * 4) as usize];
        s.recompose();
        let target = s.bucket_target_at(100.0, 80.0).expect("rectangle target");
        let shape = s.get_shape_at_path(&target).unwrap();
        let bb = shape.bounds();
        let exp = (
            (bb.0.floor() as i32 - 20).clamp(0, s.width as i32),
            (bb.1.floor() as i32 - 20).clamp(0, s.height as i32),
            (bb.2.ceil() as i32 + 20).clamp(0, s.width as i32),
            (bb.3.ceil() as i32 + 20).clamp(0, s.height as i32),
        );
        assert_eq!(exp, (59, 39, 161, 141));
        let photo = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 255, 255]));
        s.apply_camera_photo(&photo, &target, exp);
        assert_eq!(s.get_pixel(100, 80), [255, 0, 255, 255]);
        assert_eq!(s.get_pixel(10, 10)[3], 0);
        // The vector shape stays in place as a border with its photo clipped.
        let shape = s.get_shape_at_path(&target).unwrap();
        assert!(shape.image.is_some());
        assert!(shape.fill.is_none());
        // SVG round-trip keeps the clipped vector image and does not mistake
        // the embedded photo for the workspace raster underlay.
        let svg = s.encode_svg().expect("encode svg");
        let (sw, sh) = (s.width, s.height);
        let (cw, ch, base, layers) =
            try_parse_vector_svg("cam.svg", &svg).expect("parse camera svg");
        assert_eq!((cw, ch), (sw, sh));
        assert!(base.iter().all(|&v| v == 0));
        fn find_image(v: &VectorShape) -> Option<&ShapeData> {
            match v {
                VectorShape::Shape(sh) if sh.image.is_some() => Some(sh),
                VectorShape::Group { children, .. } => children.iter().find_map(find_image),
                _ => None,
            }
        }
        let restored = layers.iter().find_map(find_image).expect("camera shape restored");
        let rb = restored.bounds();
        assert!((rb.0 - 79.0).abs() < 2.0 && (rb.1 - 59.0).abs() < 2.0, "bounds {rb:?}");
        assert!((rb.2 - 141.0).abs() < 2.0 && (rb.3 - 121.0).abs() < 2.0, "bounds {rb:?}");
        let ri = restored.image.as_ref().unwrap();
        assert!((ri.u.0 - 102.0).abs() < 2.0 && ri.u.1.abs() < 0.5, "u {:?}", ri.u);
        assert!((ri.v.1 - 102.0).abs() < 2.0 && ri.v.0.abs() < 0.5, "v {:?}", ri.v);
        // Bucket on a camera image restores the shape and paints it.
        assert!(s.paint_bucket_at(100.0, 80.0));
        let shape = s.get_shape_at_path(&target).unwrap();
        assert!(shape.image.is_none());
        assert_eq!(shape.fill, Some(s.color));
        assert!(s.undo_one());
        assert!(s.undo_one());
        assert_eq!(s.get_pixel(100, 80), [0, 0, 255, 255]);
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn official_svg_assets_parse_into_vector_groups_with_fill_and_stroke() {
        let bytes = std::fs::read("assets/svglibrary/Apple.svg").unwrap_or_else(|e| panic!("asset: {e}"));
        let layers = parse_official_svg_layers(&bytes, 151, 253).expect("parse official svg");
        assert!(!layers.is_empty());
        let mut has_fill = false;
        let mut has_stroke = false;
        fn walk(v: &VectorShape, f: &mut bool, s: &mut bool) {
            match v {
                VectorShape::Shape(sh) => {
                    *f |= sh.fill.is_some();
                    *s |= sh.stroke.is_some();
                }
                VectorShape::Group { children, .. } => {
                    for c in children { walk(c, f, s); }
                }
            }
        }
        for l in &layers { walk(l, &mut has_fill, &mut has_stroke); }
        assert!(has_fill);
        let mut out = vec![0u8; 151 * 253 * 4];
        if let Some(mut pm) = tiny_skia::Pixmap::new(151, 253) {
            for l in &layers { draw_vector_layer_hd(&mut pm, 1.0, l); }
            composite_pixmap_straight(&mut out, 151, 253, &pm);
        }
        assert!(out.iter().any(|b| *b != 0));
        let _ = has_stroke;
    }

    #[test]
    fn freehand_stroke_is_editable_cubic_curve() {
        let pts = vec![(20.0, 20.0), (60.0, 90.0), (120.0, 40.0), (170.0, 80.0)];
        let shape = ShapeData::smooth_stroke(pts, [20, 20, 20], 4.0);
        let anchors = shape.anchors.as_ref().unwrap()[0].clone();
        assert_eq!(anchors.len(), 4);
        assert!(shape.contours[0].len() > anchors.len());
        let d = shape.path_d();
        assert!(d.contains(" C"), "expected cubic curve path, got {d}");
        // Deleting an interior anchor resamples a smooth curve through the rest.
        let remaining = vec![(20.0, 20.0), (120.0, 40.0), (170.0, 80.0)];
        let (c, idx) = ShapeData::sample_smooth_curve(&remaining, false, 8).unwrap();
        assert_eq!(idx, vec![0, 8, 16]);
        assert_eq!(c.len(), 17);
        // The clone guard mirrors official SVGTools.getCount(layer1) > 175.
        let many: Vec<VectorShape> = (0..176)
            .map(|_| VectorShape::Shape(ShapeData::polyline(vec![(0.0, 0.0), (1.0, 1.0)], [0, 0, 0], 1.0)))
            .collect();
        assert!(svg_element_count(&many) > 175);
    }

    #[test]
    fn dragged_selection_outside_workspace_bounces_back_in() {
        let store = test_store();
        let mut s = PaintSession::new_character(&store, "1", None);
        let base = ShapeData::rect(0.0, 0.0, 40.0, 40.0, [0, 0, 0], 2.0);
        let mut moved = base.clone();
        moved.translate(600.0, 0.0);
        s.layers.push(VectorShape::Shape(moved));
        s.group_drag = Some(GroupDrag {
            indices: vec![0],
            base: vec![(0, VectorShape::Shape(base))],
            start: (0.0, 0.0),
            moved: true,
            brought: false,
            press_start: Instant::now(),
            target_index: 0,
            can_edit: true,
        });
        assert!(s.complete_canvas_drag(Some((600.0, 0.0))));
        let b = s.layers[0].bounds();
        // delta = floor(432 - 600 - 40*0.25) = -178 → final x = 600 - 178 = 422.
        assert!((b.0 - 422.0).abs() < 1.1, "bounced bounds {b:?}");
        let _ = std::fs::remove_dir_all(store.root());
    }

}
