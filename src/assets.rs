//! Bundled asset discovery, media-library catalogue and rasterisation helpers.
//!
//! This module has no GUI dependency.  The desktop front-end converts
//! [`RasterImage`] values into GPU textures.

use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Locate the bundled `assets/` directory for dev runs (`cargo run`) and for a
/// `.app` bundle (`Contents/Resources/assets`).
pub fn locate_assets() -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("SCRATCHJR_RUST_ASSETS") {
        candidates.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets"));
            candidates.push(dir.join("../Resources/assets"));
            // target/debug/scratchjr-rust -> project root
            candidates.push(dir.join("../../assets"));
            candidates.push(dir.join("../../../assets"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets"));
        candidates.push(cwd.join("../assets"));
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"));

    for c in candidates {
        if c.join("media.json").is_file() && c.join("svglibrary").is_dir() {
            return fs::canonicalize(&c).map_err(|e| format!("cannot resolve assets path: {e}"));
        }
    }
    Err("could not locate bundled ScratchJr assets (set SCRATCHJR_RUST_ASSETS)".into())
}

#[derive(Clone, Debug)]
pub struct MediaItem {
    pub md5: String,
    pub width: f32,
    pub height: f32,
    pub ext: String,
    pub name: String,
    pub order: String,
    pub tags: Vec<String>,
}

impl MediaItem {
    pub fn category(&self) -> String {
        self.order
            .split(',')
            .nth(1)
            .unwrap_or("other")
            .trim()
            .to_string()
    }

    pub fn display_category(&self) -> String {
        let c = self.category();
        match c.split_once(' ') {
            Some((_, rest)) if !rest.is_empty() => {
                let mut chars = rest.chars();
                match chars.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
                    None => rest.to_string(),
                }
            }
            _ => c,
        }
    }
}

/// Catalogue parsed from `media.json`.
#[derive(Clone, Debug, Default)]
pub struct MediaLibrary {
    pub sprites: Vec<MediaItem>,
    pub backgrounds: Vec<MediaItem>,
    pub sounds: Vec<String>,
    pub samples: Vec<String>,
    pub library_path: String,
    keys: HashMap<String, usize>,
}

impl MediaLibrary {
    pub fn load(assets: &Path) -> Result<Self, String> {
        let path = assets.join("media.json");
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let value: Value =
            serde_json::from_str(&text).map_err(|e| format!("invalid media.json: {e}"))?;
        let parse_items = |key: &str| -> Vec<MediaItem> {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| {
                            let o = v.as_object()?;
                            let md5 = o.get("md5")?.as_str()?.to_string();
                            let width =
                                o.get("width").and_then(Value::as_f64).unwrap_or(100.0) as f32;
                            let height =
                                o.get("height").and_then(Value::as_f64).unwrap_or(100.0) as f32;
                            let ext = o
                                .get("ext")
                                .and_then(Value::as_str)
                                .unwrap_or("svg")
                                .to_string();
                            let name = o
                                .get("name")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                                .unwrap_or_else(|| {
                                    md5.trim_end_matches(&format!(".{ext}")).to_string()
                                });
                            let order = o
                                .get("order")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let tags = o
                                .get("tags")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|x| x.as_str().map(str::to_string))
                                        .collect()
                                })
                                .unwrap_or_default();
                            Some(MediaItem {
                                md5,
                                width,
                                height,
                                ext,
                                name,
                                order,
                                tags,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let sprites = parse_items("sprites");
        let backgrounds = parse_items("backgrounds");
        let strings = |key: &str| -> Vec<String> {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut keys: HashMap<String, usize> = HashMap::new();
        for (i, item) in sprites.iter().enumerate() {
            keys.insert(item.md5.clone(), i);
        }
        for (i, item) in backgrounds.iter().enumerate() {
            keys.insert(item.md5.clone(), i + 100000);
        }
        Ok(Self {
            sprites,
            backgrounds,
            sounds: strings("sounds"),
            samples: strings("samples"),
            library_path: value
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("./svglibrary/")
                .to_string(),
            keys,
        })
    }

    pub fn is_library_key(&self, md5: &str) -> bool {
        self.keys.contains_key(md5)
    }

    pub fn background(&self, md5: &str) -> Option<&MediaItem> {
        self.backgrounds.iter().find(|b| b.md5 == md5)
    }

    pub fn sprite(&self, md5: &str) -> Option<&MediaItem> {
        self.sprites.iter().find(|s| s.md5 == md5)
    }

    /// Sprite categories in the original gallery order.
    pub fn sprite_categories(&self) -> Vec<String> {
        let mut seen = Vec::new();
        for s in &self.sprites {
            let c = s.category();
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
        seen
    }
}

/// Premultiplied-alpha RGBA raster image plus its logical (CSS pixel) size.
#[derive(Clone, Debug)]
pub struct RasterImage {
    pub width: u32,
    pub height: u32,
    pub logical_width: f32,
    pub logical_height: f32,
    /// RGBA, premultiplied alpha, row-major, top-left origin.
    pub pixels: Vec<u8>,
}

/// Rasterise SVG bytes (via resvg/usvg) or decode PNG/JPEG bytes (via `image`).
/// `render_scale` applies only to SVG; PNGs keep their native resolution and
/// logical size.
pub fn rasterize(filename: &str, bytes: &[u8], render_scale: f32) -> Result<RasterImage, String> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".svg") {
        rasterize_svg(bytes, render_scale.max(0.25))
    } else {
        decode_raster(bytes)
    }
}

pub fn decode_raster(bytes: &[u8]) -> Result<RasterImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("cannot decode image: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut pixels = rgba.into_raw();
    // tiny-skia / egui premultiplied texture upload: premultiply alpha.
    for px in pixels.chunks_mut(4) {
        let a = px[3] as u32;
        px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
        px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
        px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
    }
    Ok(RasterImage {
        width: w,
        height: h,
        logical_width: w as f32,
        logical_height: h as f32,
        pixels,
    })
}

pub fn rasterize_svg(bytes: &[u8], render_scale: f32) -> Result<RasterImage, String> {
    let opt = resvg::usvg::Options::default();
    let tree =
        resvg::usvg::Tree::from_data(bytes, &opt).map_err(|e| format!("invalid SVG: {e}"))?;
    let size = tree.size();
    let lw = size.width();
    let lh = size.height();
    if lw <= 0.0 || lh <= 0.0 {
        return Err("SVG has zero size".into());
    }
    let pw = ((lw * render_scale).ceil() as u32).max(1);
    let ph = ((lh * render_scale).ceil() as u32).max(1);
    let mut pixmap =
        tiny_skia::Pixmap::new(pw, ph).ok_or_else(|| "cannot allocate SVG bitmap".to_string())?;
    let sx = pw as f32 / lw;
    let sy = ph as f32 / lh;
    let transform = tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(RasterImage {
        width: pw,
        height: ph,
        logical_width: lw,
        logical_height: lh,
        pixels: pixmap.take(),
    })
}

/// Logical dimensions of an SVG without rasterising it.
pub fn svg_logical_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
    Some((tree.size().width(), tree.size().height()))
}

/// Discover library or project files by name.  Kept here so both storage and
/// the GUI use the same order.
pub fn find_in_assets(assets: &Path, filename: &str) -> Option<PathBuf> {
    let candidates = [
        assets.join("svglibrary").join(filename),
        assets.join("pnglibrary").join(filename),
        assets.join("sounds").join(filename),
        assets.join("assets").join("sounds").join(filename),
        assets.join("assets").join(filename),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_library_loads_and_contains_mascot() {
        let assets = locate_assets().unwrap();
        let lib = MediaLibrary::load(&assets).unwrap();
        assert!(lib.sprites.len() > 100);
        assert!(lib.backgrounds.len() > 20);
        let tic = lib.sprite("Blue.svg").unwrap();
        assert_eq!(tic.name, "Tic");
        assert_eq!((tic.width, tic.height), (151.0, 253.0));
        assert!(lib.is_library_key("Farm.svg"));
        assert!(lib.sounds.contains(&"pop.mp3".to_string()));
    }

    #[test]
    fn svg_rasterizes_with_logical_dimensions() {
        let assets = locate_assets().unwrap();
        let p = find_in_assets(&assets, "Blue.svg").unwrap();
        let bytes = fs::read(p).unwrap();
        let img = rasterize("Blue.svg", &bytes, 2.0).unwrap();
        assert_eq!((img.logical_width, img.logical_height), (151.0, 253.0));
        assert_eq!((img.width, img.height), (302, 506));
        assert_eq!(img.pixels.len(), 302 * 506 * 4);
    }
}
