//! Core, UI-independent ScratchJr project model and original JSON codec.
//!
//! The layouts here follow `Page.js`, `Sprite.js`, `Project.js` and the sample
//! project files in `src/app/samples/`.

use crate::blocks::{Arg, Block, BlockKind, Script};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

pub const STAGE_WIDTH: f32 = 480.0;
pub const STAGE_HEIGHT: f32 = 360.0;
pub const GRID_SIZE: f32 = 24.0;
pub const STATUS_BAR_HEIGHT: f32 = 360.0 - GRID_SIZE; // 336: hop clamping bound
pub const PROJECT_VERSION: &str = "iOSv01";
pub const DEFAULT_SPRITE_MD5: &str = "Blue.svg";

/// Metadata stored alongside the project JSON in ScratchJr's projects table
/// and in exported `.sjr` `project/data.json` files.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectMeta {
    pub name: String,
    pub version: String,
    pub deleted: String,
    pub mtime: String,
    pub ctime: String,
    pub gallery: Option<String>,
    pub is_gift: Option<String>,
    pub thumbnail: Option<Thumbnail>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thumbnail {
    pub pagecount: u32,
    pub md5: Option<String>,
}

impl Default for ProjectMeta {
    fn default() -> Self {
        Self {
            name: "Project".into(),
            version: PROJECT_VERSION.into(),
            deleted: "NO".into(),
            mtime: "0".into(),
            ctime: "".into(),
            gallery: None,
            is_gift: None,
            thumbnail: Some(Thumbnail {
                pagecount: 1,
                md5: None,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub meta: ProjectMeta,
    pub data: ProjectData,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectData {
    pub current_page: String,
    pub pages: Vec<Page>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: String,
    pub num: u32,
    pub background: Option<String>,
    pub text_start_at: f32,
    pub last_sprite: Option<String>,
    pub sprites: Vec<Sprite>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpriteType {
    Sprite,
    Text,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextData {
    pub text: String,
    pub color: String,
    pub fontsize: f32,
}

/// A ScratchJr character, or a text box when `kind == SpriteType::Text`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    pub id: String,
    pub name: String,
    pub kind: SpriteType,
    pub md5: Option<String>,
    pub x: f32,
    pub y: f32,
    pub home_x: f32,
    pub home_y: f32,
    pub angle: f32,
    pub scale: f32,
    pub default_scale: f32,
    pub home_scale: f32,
    pub flip: bool,
    pub home_flip: bool,
    pub shown: bool,
    pub home_shown: bool,
    pub speed: f32,
    /// Native bitmap dimensions (after SVG rasterisation) at scale 1.
    pub w: f32,
    pub h: f32,
    pub cx: f32,
    pub cy: f32,
    pub sounds: Vec<String>,
    pub scripts: Vec<Script>,
    pub text: Option<TextData>,

    // --- Runtime presentation fields (never serialised) ---
    pub opacity: f32,
    pub balloon: Option<String>,
}

impl Sprite {
    pub fn new_character(id: String, name: String, md5: String, w: f32, h: f32) -> Self {
        let scale = 0.5;
        Self {
            id,
            name,
            kind: SpriteType::Sprite,
            md5: Some(md5),
            x: 240.0,
            y: 180.0,
            home_x: 240.0,
            home_y: 180.0,
            angle: 0.0,
            scale,
            default_scale: scale,
            home_scale: scale,
            flip: false,
            home_flip: false,
            shown: true,
            home_shown: true,
            speed: 2.0,
            w,
            h,
            cx: (w / 2.0).floor(),
            cy: (h / 2.0).floor(),
            sounds: vec!["pop.mp3".into()],
            scripts: Vec::new(),
            text: None,
            opacity: 1.0,
            balloon: None,
        }
    }

    pub fn new_text(id: String, page_text_start_at: f32) -> Self {
        let fontsize = 36.0;
        let h = fontsize * 1.35;
        Self {
            id,
            name: String::new(),
            kind: SpriteType::Text,
            md5: None,
            x: 240.0,
            y: page_text_start_at,
            home_x: 240.0,
            home_y: page_text_start_at,
            angle: 0.0,
            scale: 1.0,
            default_scale: 1.0,
            home_scale: 1.0,
            flip: false,
            home_flip: false,
            shown: true,
            home_shown: true,
            speed: 2.0,
            w: 0.0,
            h,
            cx: 0.0,
            cy: 32.0 * 1.35 / 2.0,
            sounds: Vec::new(),
            scripts: Vec::new(),
            text: Some(TextData {
                text: String::new(),
                color: "#1b2a34".into(),
                fontsize,
            }),
            opacity: 1.0,
            balloon: None,
        }
    }

    pub fn is_text(&self) -> bool {
        self.kind == SpriteType::Text
    }

    /// Reset to home position/orientation, matching `Sprite.goHome()`.
    pub fn go_home(&mut self) {
        self.x = self.home_x;
        self.y = self.home_y;
        self.scale = self.home_scale;
        self.shown = self.home_shown;
        self.opacity = if self.shown { 1.0 } else { 0.0 };
        self.wrap();
        self.angle = 0.0;
    }

    /// Wrap the sprite centre around the 480x360 torus (`Sprite.wrapChar`).
    pub fn wrap(&mut self) {
        if self.is_text() {
            let max = if self.cx > 480.0 { self.cx } else { 480.0 };
            let min = if self.cx > 480.0 {
                480.0 - self.cx
            } else {
                0.0
            };
            if self.x < min {
                self.x += max;
            }
            if self.y < 0.0 {
                self.y += 360.0;
            }
            if self.x >= max {
                self.x -= max;
            }
            if self.y >= 360.0 {
                self.y -= 360.0;
            }
            return;
        }
        if self.x < 0.0 {
            self.x += 480.0;
        }
        if self.y < 0.0 {
            self.y += 360.0;
        }
        if self.x >= 480.0 {
            self.x -= 480.0;
        }
        if self.y >= 360.0 {
            self.y -= 360.0;
        }
    }

    /// Clamp scale so the sprite is between 36 px and 360 px, exactly like
    /// `Sprite.getScale()` in the original implementation.
    pub fn clamp_scale(&self, n: f32) -> f32 {
        if self.w <= 0.0 || self.h <= 0.0 {
            return n.max(0.05);
        }
        let max_dim = self.w.max(self.h);
        let min_dim = self.w.min(self.h);
        let mins = (max_dim * n).max(36.0);
        let maxs = (min_dim * n).min(360.0);
        if mins == 36.0 {
            return 36.0 / max_dim;
        }
        if maxs == 360.0 {
            return 360.0 / min_dim;
        }
        n
    }

    pub fn set_scale_to(&mut self, n: f32) -> bool {
        let clamped = self.clamp_scale(n);
        if (clamped - self.scale).abs() < f32::EPSILON {
            return false;
        }
        self.scale = clamped;
        true
    }

    /// `Sprite.changeSizeBy(num)`: `num` is expressed in "percentage points",
    /// e.g. 2.0 adds 0.02 to scale.
    pub fn change_size_by(&mut self, num: f32) {
        let n = num + self.scale * 100.0;
        self.scale = self.clamp_scale(n / 100.0);
    }

    pub fn screen_left(&self) -> f32 {
        self.x - self.cx * self.scale
    }

    pub fn screen_top(&self) -> f32 {
        self.y - self.cy * self.scale
    }

    /// Sounds are resolved like `Block.getSoundName`: a pure number indexes the
    /// sprite's sound list, otherwise it is a file name.
    pub fn sound_for_arg(&self, arg: &Arg) -> Option<String> {
        match arg {
            Arg::Num(n) => {
                let idx = *n as i64;
                if idx < 0 || self.sounds.is_empty() {
                    None
                } else {
                    Some(self.sounds[idx as usize % self.sounds.len()].clone())
                }
            }
            Arg::Str(s) => {
                let trimmed = s.trim();
                if let Ok(idx) = trimmed.parse::<i64>() {
                    if self.sounds.is_empty() {
                        return None;
                    }
                    if idx as usize >= self.sounds.len() {
                        Some(self.sounds[0].clone())
                    } else {
                        Some(self.sounds[(idx.max(0)) as usize].clone())
                    }
                } else if s.is_empty() {
                    None
                } else {
                    Some(s.clone())
                }
            }
            Arg::Null => None,
        }
    }
}

impl Page {
    pub fn new(id: impl Into<String>, num: u32) -> Self {
        let id = id.into();
        let mut page = Self {
            id: id.clone(),
            num,
            background: None,
            text_start_at: 36.0,
            last_sprite: None,
            sprites: Vec::new(),
        };
        // Every new page starts with the default Blue mascot named "Tic",
        // dimensions from MediaLib: 151 x 253.
        let sprite = Sprite::new_character(
            page.unique_sprite_id("Tic"),
            "Tic".into(),
            DEFAULT_SPRITE_MD5.into(),
            151.0,
            253.0,
        );
        let sid = sprite.id.clone();
        page.sprites.push(sprite);
        page.last_sprite = Some(sid);
        page
    }

    /// Choose `<base> N` with the smallest unused N, mirroring `getIdFor`.
    pub fn unique_sprite_id(&self, base: &str) -> String {
        let mut n = 1;
        loop {
            let candidate = format!("{base} {n}");
            if !self.sprites.iter().any(|s| s.id == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    pub fn sprite(&self, id: &str) -> Option<&Sprite> {
        self.sprites.iter().find(|s| s.id == id)
    }

    pub fn sprite_mut(&mut self, id: &str) -> Option<&mut Sprite> {
        self.sprites.iter_mut().find(|s| s.id == id)
    }

    pub fn sprite_index(&self, id: &str) -> Option<usize> {
        self.sprites.iter().position(|s| s.id == id)
    }

    pub fn add_character(&mut self, md5: &str, name: &str, w: f32, h: f32) -> String {
        let id = self.unique_sprite_id(name);
        let spr = Sprite::new_character(id.clone(), name.into(), md5.into(), w, h);
        self.sprites.push(spr);
        self.last_sprite = Some(id.clone());
        id
    }

    pub fn add_text(&mut self) -> String {
        let id = self.unique_sprite_id("Text");
        let spr = Sprite::new_text(id.clone(), self.text_start_at);
        self.sprites.push(spr);
        self.last_sprite = Some(id.clone());
        id
    }

    pub fn renumber(&mut self) {
        for (i, s) in self.sprites.iter_mut().enumerate() {
            let _ = i;
            let _ = s;
        }
    }
}

impl ProjectData {
    pub fn current_page_index(&self) -> usize {
        self.pages
            .iter()
            .position(|p| p.id == self.current_page)
            .unwrap_or(0)
    }

    pub fn page(&self) -> &Page {
        &self.pages[self.current_page_index()]
    }

    pub fn page_mut(&mut self) -> &mut Page {
        let idx = self.current_page_index();
        &mut self.pages[idx]
    }

    pub fn switch_page(&mut self, index: usize) -> bool {
        if index >= self.pages.len() {
            return false;
        }
        self.current_page = self.pages[index].id.clone();
        true
    }
}

#[allow(dead_code)]
fn rewrite_page_blocks(blocks: &mut Vec<Block>, split: i32, delta: i32) {
    for b in blocks.iter_mut() {
        if b.kind == BlockKind::GotoPage {
            let n = match &b.arg {
                Arg::Num(n) => *n as i32,
                Arg::Str(s) => s.trim().parse::<i32>().unwrap_or(0),
                _ => 0,
            };
            if n >= split {
                b.arg = Arg::Num((n + delta) as f64);
            }
        }
        rewrite_page_blocks(&mut b.inside, split, delta);
    }
}

fn remap_page_blocks(blocks: &mut Vec<Block>, map: &[(i32, i32)]) {
    for b in blocks.iter_mut() {
        if b.kind == BlockKind::GotoPage {
            let n = match &b.arg {
                Arg::Num(n) => *n as i32,
                Arg::Str(s) => s.trim().parse::<i32>().unwrap_or(0),
                _ => 0,
            };
            if let Some((_, new_n)) = map.iter().find(|(old, _)| *old == n) {
                b.arg = Arg::Num(*new_n as f64);
            }
        }
        remap_page_blocks(&mut b.inside, map);
    }
}

fn remove_page_targets(blocks: &mut Vec<Block>, target: i32) {
    blocks.retain_mut(|b| {
        let mut kill = false;
        if b.kind == BlockKind::GotoPage {
            let n = match &b.arg {
                Arg::Num(n) => *n as i32,
                Arg::Str(s) => s.trim().parse::<i32>().unwrap_or(0),
                _ => 0,
            };
            if n == target {
                kill = true;
            } else if n > target {
                b.arg = Arg::Num((n - 1) as f64);
            }
        }
        remove_page_targets(&mut b.inside, target);
        !kill
    });
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        let page = Page::new("page 1", 1);
        Self {
            meta: ProjectMeta {
                name: name.into(),
                ..ProjectMeta::default()
            },
            data: ProjectData {
                current_page: "page 1".into(),
                pages: vec![page],
            },
        }
    }

    pub fn page(&self) -> &Page {
        self.data.page()
    }

    pub fn page_mut(&mut self) -> &mut Page {
        self.data.page_mut()
    }

    /// Add a page after the current one and make it current, matching the
    /// original "+ page" action.
    pub fn add_page_after_current(&mut self) -> usize {
        let cur = self.data.current_page_index();
        let mut n = self.data.pages.len() as u32 + 1;
        let id = loop {
            let candidate = format!("page {n}");
            if !self.data.pages.iter().any(|p| p.id == candidate) {
                break candidate;
            }
            n += 1;
        };
        let mut page = Page::new(id.clone(), 0);
        page.last_sprite = page.sprites.first().map(|s| s.id.clone());
        // Official `new Page(...)` appends directly to the end of the page
        // list (`ScratchJr.stage.pages.push`); existing `gotopage` numbers are
        // left untouched.
        let _ = cur;
        let insert_at = self.data.pages.len();
        self.data.pages.push(page);
        self.renumber_pages();
        self.data.current_page = id;
        insert_at
    }

    pub fn renumber_pages(&mut self) {
        for (i, p) in self.data.pages.iter_mut().enumerate() {
            p.num = i as u32 + 1;
        }
    }

    pub fn delete_page(&mut self, index: usize) -> bool {
        if index >= self.data.pages.len() {
            return false;
        }
        let was_current = self.data.current_page_index() == index;
        let deleted_num = (index + 1) as i32;
        if self.data.pages.len() == 1 {
            // Official fallback: deleting the only page leaves a fresh blank
            // page with the default Tic mascot.
            self.data.pages = vec![Page::new("page 1", 1)];
            self.data.current_page = "page 1".into();
            return true;
        }
        self.data.pages.remove(index);
        // Remove gotopage blocks pointing at the deleted page and decrement
        // higher targets (official Stage.removePageBlocks).
        for p in &mut self.data.pages {
            for spr in &mut p.sprites {
                for script in &mut spr.scripts {
                    let mut it = script.drain(..).collect::<Vec<_>>();
                    remove_page_targets(&mut it, deleted_num);
                    *script = it;
                }
                spr.scripts.retain(|s| !s.is_empty());
            }
        }
        self.renumber_pages();
        if was_current {
            // Official switches to the first page after deleting the current.
            self.data.current_page = self.data.pages[0].id.clone();
        }
        true
    }

    /// Reorder pages, preserving the current page identity and remapping every
    /// `gotopage` argument through the old->new page number mapping.
    pub fn move_page(&mut self, from: usize, to: usize) -> bool {
        let n = self.data.pages.len();
        if from >= n || to >= n || from == to {
            return false;
        }
        let old_ids: Vec<String> = self.data.pages.iter().map(|p| p.id.clone()).collect();
        let page = self.data.pages.remove(from);
        self.data.pages.insert(to, page);
        self.renumber_pages();
        let map: Vec<(i32, i32)> = old_ids
            .iter()
            .enumerate()
            .map(|(old_i, id)| {
                let new_i = self
                    .data
                    .pages
                    .iter()
                    .position(|p| &p.id == id)
                    .unwrap_or(old_i);
                ((old_i + 1) as i32, (new_i + 1) as i32)
            })
            .collect();
        for p in &mut self.data.pages {
            for spr in &mut p.sprites {
                for script in &mut spr.scripts {
                    remap_page_blocks(script, &map);
                }
            }
        }
        true
    }

    pub fn rename(&mut self, name: impl Into<String>) {
        self.meta.name = name.into();
    }

    /// Deep copy with a fresh name.  The caller assigns a fresh storage id.
    pub fn duplicate_as(&self, name: impl Into<String>) -> Project {
        let mut p = self.clone();
        p.meta.name = name.into();
        p.meta.is_gift = None;
        p
    }
}

// ---------------------------------------------------------------------------
// Original JSON codec
// ---------------------------------------------------------------------------

fn opt_str(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(|v| match v {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    })
}

fn num_or(map: &Map<String, Value>, key: &str, default: f32) -> f32 {
    map.get(key)
        .and_then(Value::as_f64)
        .map(|n| n as f32)
        .unwrap_or(default)
}

fn bool_or(map: &Map<String, Value>, key: &str, default: bool) -> bool {
    map.get(key).and_then(Value::as_bool).unwrap_or(default)
}

impl Project {
    /// Parse the metadata wrapper found in `.sjr` `project/data.json` and in
    /// ScratchJr's `projects` table.  `json` may be either an object or a
    /// JSON-encoded string (the database stores it as text).
    pub fn from_wrapper(value: &Value) -> Result<Project, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "project metadata is not a JSON object".to_string())?;
        let data_value: Value = match obj.get("json") {
            Some(Value::String(s)) if !s.trim().is_empty() => serde_json::from_str(s)
                .map_err(|e| format!("invalid embedded project JSON: {e}"))?,
            Some(v @ Value::Object(_)) => v.clone(),
            _ => return Err("project has no json payload".into()),
        };
        let data = ProjectData::from_json(&data_value)?;

        let thumbnail = match obj.get("thumbnail") {
            Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok(),
            Some(v) => Some(v.clone()),
            None => None,
        }
        .and_then(|v| {
            v.as_object().map(|m| Thumbnail {
                pagecount: m.get("pagecount").and_then(Value::as_u64).unwrap_or(1) as u32,
                md5: opt_str(m, "md5"),
            })
        });

        let mut meta = ProjectMeta {
            name: opt_str(obj, "name").unwrap_or_else(|| "Project".into()),
            version: opt_str(obj, "version").unwrap_or_else(|| PROJECT_VERSION.into()),
            deleted: opt_str(obj, "deleted").unwrap_or_else(|| "NO".into()),
            mtime: opt_str(obj, "mtime").unwrap_or_else(|| "0".into()),
            ctime: opt_str(obj, "ctime").unwrap_or_default(),
            gallery: opt_str(obj, "gallery").filter(|s| !s.is_empty()),
            is_gift: opt_str(obj, "isgift"),
            thumbnail,
        };
        if meta.version.is_empty() {
            meta.version = PROJECT_VERSION.into();
        }
        Ok(Project { meta, data })
    }

    /// Build the wrapper object written to `.sjr` `project/data.json`.
    pub fn to_wrapper_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("name".into(), json!(self.meta.name));
        obj.insert("version".into(), json!(self.meta.version));
        obj.insert("deleted".into(), json!(self.meta.deleted));
        obj.insert("mtime".into(), json!(self.meta.mtime));
        if !self.meta.ctime.is_empty() {
            obj.insert("ctime".into(), json!(self.meta.ctime));
        }
        if let Some(g) = &self.meta.gallery {
            obj.insert("gallery".into(), json!(g));
        }
        if let Some(g) = &self.meta.is_gift {
            obj.insert("isgift".into(), json!(g));
        }
        if let Some(t) = &self.meta.thumbnail {
            let mut th = Map::new();
            th.insert("pagecount".into(), json!(t.pagecount));
            if let Some(md5) = &t.md5 {
                th.insert("md5".into(), json!(md5));
            }
            obj.insert("thumbnail".into(), Value::Object(th));
        }
        obj.insert("json".into(), self.data.to_json());
        Value::Object(obj)
    }

    /// Compatibility with `Project.getProject`: export only the data payload.
    pub fn to_data_json(&self) -> Value {
        self.data.to_json()
    }

    pub fn from_data_json(value: &Value) -> Result<Project, String> {
        let data = ProjectData::from_json(value)?;
        Ok(Project {
            meta: ProjectMeta::default(),
            data,
        })
    }
}

impl ProjectData {
    pub fn from_json(value: &Value) -> Result<ProjectData, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "project data is not a JSON object".to_string())?;
        let page_ids: Vec<String> = obj
            .get("pages")
            .and_then(Value::as_array)
            .ok_or_else(|| "project data has no pages array".to_string())?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        if page_ids.is_empty() {
            return Err("project has no pages".into());
        }
        let mut pages = Vec::new();
        for (i, id) in page_ids.iter().enumerate() {
            let page_val = obj
                .get(id)
                .ok_or_else(|| format!("missing page data for {id:?}"))?;
            pages.push(Page::from_json(id, i as u32 + 1, page_val)?);
        }
        let current = opt_str(obj, "currentPage")
            .filter(|c| page_ids.contains(c))
            .unwrap_or_else(|| page_ids[0].clone());
        Ok(ProjectData {
            current_page: current,
            pages,
        })
    }

    pub fn to_json(&self) -> Value {
        let mut obj = Map::new();
        let ids: Vec<Value> = self.pages.iter().map(|p| json!(p.id)).collect();
        obj.insert("pages".into(), Value::Array(ids));
        obj.insert("currentPage".into(), json!(self.current_page));
        for page in &self.pages {
            obj.insert(page.id.clone(), page.to_json());
        }
        Value::Object(obj)
    }
}

impl Page {
    pub fn from_json(id: &str, fallback_num: u32, value: &Value) -> Result<Page, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| format!("page {id:?} is not an object"))?;
        let background = opt_str(obj, "md5").filter(|s| !s.is_empty() && s != "undefined");
        let text_start_at = num_or(obj, "textstartat", 36.0);
        let num = obj
            .get("num")
            .and_then(Value::as_f64)
            .map(|n| n as u32)
            .unwrap_or(fallback_num);
        let sprite_ids: Vec<String> = obj
            .get("sprites")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let mut sprites: Vec<Sprite> = Vec::new();
        for sid in &sprite_ids {
            if let Some(sv) = obj.get(sid) {
                sprites.push(Sprite::from_json(sid, sv));
            }
        }

        // `layers` is the z-order list of the page's DOM children after the
        // background.  Re-order existing sprites accordingly and ignore stale
        // layer entries.
        if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
            let mut ordered = Vec::with_capacity(sprites.len());
            let mut used = HashSet::new();
            for layer in layers {
                if let Some(lid) = layer.as_str() {
                    if let Some(pos) = sprites.iter().position(|s| s.id == lid) {
                        if used.insert(pos) {
                            ordered.push(sprites[pos].clone());
                        }
                    }
                }
            }
            for (i, s) in sprites.iter().enumerate() {
                if !used.contains(&i) {
                    ordered.push(s.clone());
                }
            }
            sprites = ordered;
        }

        let first_sprite = sprites
            .iter()
            .find(|s| !s.is_text())
            .or_else(|| sprites.first())
            .map(|s| s.id.clone());
        let last_sprite = opt_str(obj, "lastSprite")
            .filter(|s| sprites.iter().any(|sp| &sp.id == s))
            .or(first_sprite)
            .filter(|s| !s.is_empty());

        Ok(Page {
            id: id.to_string(),
            num,
            background,
            text_start_at,
            last_sprite,
            sprites,
        })
    }

    pub fn to_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("textstartat".into(), json!(self.text_start_at));
        if let Some(md5) = &self.background {
            obj.insert("md5".into(), json!(md5));
        }
        obj.insert("num".into(), json!(self.num));
        obj.insert(
            "sprites".into(),
            json!(self
                .sprites
                .iter()
                .map(|s| s.id.clone())
                .collect::<Vec<_>>()),
        );
        obj.insert(
            "layers".into(),
            json!(self
                .sprites
                .iter()
                .map(|s| s.id.clone())
                .collect::<Vec<_>>()),
        );
        match &self.last_sprite {
            Some(id) if self.sprites.iter().any(|s| &s.id == id) => {
                // `encodePage` points lastSprite at the first character when
                // the currently selected sprite is a text box.
                let resolved = self
                    .sprites
                    .iter()
                    .find(|s| &s.id == id)
                    .filter(|s| !s.is_text())
                    .map(|s| s.id.clone())
                    .or_else(|| {
                        self.sprites
                            .iter()
                            .find(|s| !s.is_text())
                            .map(|s| s.id.clone())
                    });
                if let Some(r) = resolved {
                    obj.insert("lastSprite".into(), json!(r));
                }
            }
            _ => {
                if let Some(s) = self.sprites.iter().find(|s| !s.is_text()) {
                    obj.insert("lastSprite".into(), json!(s.id));
                }
            }
        }
        for sprite in &self.sprites {
            obj.insert(sprite.id.clone(), sprite.to_json());
        }
        Value::Object(obj)
    }
}

impl Sprite {
    pub fn from_json(id: &str, value: &Value) -> Sprite {
        let obj = value.as_object();
        let get = |k: &str| obj.and_then(|m| m.get(k));
        let s = |k: &str| obj.and_then(|m| opt_str(m, k));
        let n = |k: &str, d: f32| obj.map(|m| num_or(m, k, d)).unwrap_or(d);
        let b = |k: &str, d: bool| obj.map(|m| bool_or(m, k, d)).unwrap_or(d);

        let is_text = s("type").as_deref() == Some("text");
        let w = n("w", 0.0);
        let h = n("h", 0.0);
        let sounds = get("sounds")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| match v {
                        Value::String(s) => Some(s.clone()),
                        Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                if is_text {
                    Vec::new()
                } else {
                    vec!["pop.mp3".into()]
                }
            });

        let mut scripts: Vec<Script> = Vec::new();
        if let Some(arr) = get("scripts").and_then(Value::as_array) {
            for strip in arr {
                if let Some(blocks) = strip.as_array() {
                    scripts.push(blocks.iter().filter_map(Block::from_json).collect());
                }
            }
        }

        let scale = n("scale", 0.5);
        let x = n("xcoor", 240.0);
        let y = n("ycoor", 180.0);
        let shown = b("shown", true);
        let text = if is_text {
            Some(TextData {
                text: s("str").unwrap_or_default(),
                color: s("color").unwrap_or_else(|| "#1b2a34".into()),
                fontsize: n("fontsize", 36.0),
            })
        } else {
            None
        };

        let mut spr = Sprite {
            id: id.to_string(),
            name: s("name").unwrap_or_else(|| id.split(' ').next().unwrap_or("Sprite").into()),
            kind: if is_text {
                SpriteType::Text
            } else {
                SpriteType::Sprite
            },
            md5: s("md5"),
            x,
            y,
            home_x: n("homex", 240.0),
            home_y: n("homey", 180.0),
            angle: n("angle", 0.0),
            scale,
            default_scale: n("defaultScale", 0.5),
            home_scale: n("homescale", 0.5),
            flip: b("flip", false),
            home_flip: b("homeflip", false),
            shown,
            home_shown: b("homeshown", true),
            speed: n("speed", 2.0),
            w,
            h,
            cx: n("cx", (w / 2.0).floor()),
            cy: n("cy", (h / 2.0).floor()),
            sounds,
            scripts,
            text,
            opacity: if shown { 1.0 } else { 0.0 },
            balloon: None,
        };
        if spr.kind == SpriteType::Sprite && spr.default_scale <= 0.0 {
            spr.default_scale = 0.5;
        }
        if spr.home_scale <= 0.0 {
            spr.home_scale = spr.default_scale;
        }
        // Original `recreateObject` defaults a missing defaultScale to 0.5.
        if obj.and_then(|m| m.get("defaultScale")).is_none() && !is_text {
            spr.default_scale = 0.5;
        }
        spr
    }

    pub fn to_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("shown".into(), json!(self.shown));
        obj.insert(
            "type".into(),
            json!(if self.is_text() { "text" } else { "sprite" }),
        );
        obj.insert("id".into(), json!(self.id));
        obj.insert("speed".into(), json!(self.speed));
        obj.insert("w".into(), json!(self.w.floor() as i64));
        obj.insert("h".into(), json!(self.h.floor() as i64));
        obj.insert("xcoor".into(), json!(self.x));
        obj.insert("ycoor".into(), json!(self.y));
        obj.insert("homex".into(), json!(self.home_x));
        obj.insert("homey".into(), json!(self.home_y));
        obj.insert("cx".into(), json!(self.cx));
        obj.insert("cy".into(), json!(self.cy));

        if self.is_text() {
            if let Some(t) = &self.text {
                obj.insert("str".into(), json!(t.text));
                obj.insert("color".into(), json!(t.color));
                obj.insert("fontsize".into(), json!(t.fontsize));
            }
        } else {
            if let Some(md5) = &self.md5 {
                obj.insert("md5".into(), json!(md5));
            }
            obj.insert("name".into(), json!(self.name));
            obj.insert("flip".into(), json!(self.flip));
            obj.insert("angle".into(), json!(self.angle));
            obj.insert("scale".into(), json!(self.scale));
            obj.insert("defaultScale".into(), json!(self.default_scale));
            obj.insert("sounds".into(), json!(self.sounds));
            obj.insert("homescale".into(), json!(self.home_scale));
            obj.insert("homeshown".into(), json!(self.home_shown));
            obj.insert("homeflip".into(), json!(self.home_flip));
            let scripts: Vec<Value> = self
                .scripts
                .iter()
                .map(|strip| Value::Array(strip.iter().map(Block::to_json).collect()))
                .collect();
            obj.insert("scripts".into(), Value::Array(scripts));
        }
        Value::Object(obj)
    }
}

/// Whether a page has any sprite scripts that can be started.
pub fn page_has_scripts(page: &Page) -> bool {
    page.sprites
        .iter()
        .any(|s| s.scripts.iter().any(|strip| !strip.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BlockKind;

    #[test]
    fn new_project_matches_original_defaults() {
        let p = Project::new("Project 1");
        assert_eq!(p.data.pages.len(), 1);
        assert_eq!(p.data.current_page, "page 1");
        let s = &p.page().sprites[0];
        assert_eq!(s.id, "Tic 1");
        assert_eq!(s.name, "Tic");
        assert_eq!(s.md5.as_deref(), Some("Blue.svg"));
        assert_eq!((s.x, s.y), (240.0, 180.0));
        assert_eq!((s.scale, s.default_scale, s.home_scale), (0.5, 0.5, 0.5));
        assert_eq!(s.sounds, vec!["pop.mp3".to_string()]);
    }

    #[test]
    fn project_json_roundtrip_preserves_blocks_and_layout() {
        let mut p = Project::new("Roundtrip");
        p.page_mut().background = Some("Farm.svg".into());
        let sid = p.page().sprites[0].id.clone();
        let mut repeat = Block::with_arg(BlockKind::Repeat, Arg::Num(4.0));
        repeat.dx = 223.0;
        repeat.dy = 30.0;
        repeat
            .inside
            .push(Block::with_arg(BlockKind::Forward, Arg::Num(1.0)));
        repeat
            .inside
            .push(Block::with_arg(BlockKind::Hop, Arg::Num(6.0)));
        p.page_mut()
            .sprite_mut(&sid)
            .unwrap()
            .scripts
            .push(vec![Block::with_arg(BlockKind::OnFlag, Arg::Null), repeat]);

        let json = p.to_data_json();
        let back = Project::from_data_json(&json).unwrap();
        assert_eq!(back.data, p.data);

        let wrapper = p.to_wrapper_json();
        let wrapped = Project::from_wrapper(&wrapper).unwrap();
        assert_eq!(wrapped.data, p.data);
    }

    #[test]
    fn wrapper_with_stringified_json_is_accepted() {
        let p = Project::new("Stringy");
        let mut w = p.to_wrapper_json();
        w["json"] = json!(p.to_data_json().to_string());
        let back = Project::from_wrapper(&w).unwrap();
        assert_eq!(back.meta.name, "Stringy");
        assert_eq!(back.data, p.data);
    }

    #[test]
    fn scale_clamp_matches_original_36_to_360_limits() {
        let s = Sprite::new_character("A 1".into(), "A".into(), "A.svg".into(), 100.0, 200.0);
        assert_eq!(s.clamp_scale(0.01), 36.0 / 200.0);
        assert_eq!(s.clamp_scale(10.0), 360.0 / 100.0);
        assert_eq!(s.clamp_scale(1.0), 1.0);
    }

    #[test]
    fn wrap_uses_torus_bounds() {
        let mut s = Sprite::new_character("A 1".into(), "A".into(), "A.svg".into(), 100.0, 100.0);
        s.x = 485.0;
        s.y = -3.0;
        s.wrap();
        assert_eq!((s.x, s.y), (5.0, 357.0));
    }
}
