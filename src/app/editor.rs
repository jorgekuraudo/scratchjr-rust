//! Editor screen orchestration: stage, sprite library, pages, block palette,
//! scripts workspace, parameter popups, paint editor, audio recording, text
//! boxes and persistence.

use super::blocks_ui::{
    self, apply_drop, arg_field_rect, detach_stack, draw_block_full, find_block, find_block_mut,
    hit_workspace_block, is_cblock_kind, layout_palette, nearest_dock, palette_category_rect,
    palette_items, shift_stack, simulate_caret_preview, BlockDrawMode, PaletteCell, PaletteItem,
    SCRIPTS_Y,
};
use super::gfx::{self, Align2, View};
use super::library::{LibraryAction, LibraryKind, LibraryModal};
use super::paint::{PaintOutput, PaintResult, PaintSession};
use super::{
    confirm_modal, dim_layer, inline_text_edit, stage, text_input_modal, AppAction, FrameInput,
    ModalDecision, TextModalResult, UiEnv,
};
use crate::assets::MediaLibrary;
use crate::audio::{AppAudio, SharedAppAudio};
use crate::blocks::{Arg, ArgType, Block, BlockKind, Script, MESSAGE_COLORS};
use crate::engine::{AlphaMask, AlphaMaskProvider, Runtime};
use crate::model::{Project, Sprite, SpriteType, STAGE_HEIGHT, STAGE_WIDTH};
use crate::record::Recorder;
use crate::storage::AppStore;
use eframe::egui::{self, Color32, Key, Painter, Pos2, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Rasterises project/library sprite artwork once per file and caches its
/// alpha bytes for pixel-accurate `ontouch` collision checks.
struct StoreMaskProvider {
    store: AppStore,
    project_id: String,
    cache: HashMap<String, Option<Arc<AlphaMask>>>,
}

impl AlphaMaskProvider for StoreMaskProvider {
    fn mask(&mut self, _project: &Project, sprite: &Sprite) -> Option<Arc<AlphaMask>> {
        let md5 = sprite.md5.clone()?;
        if let Some(hit) = self.cache.get(&md5) {
            return hit.clone();
        }
        let computed = (|| {
            let path = self
                .store
                .resolve_asset_path(&self.project_id, "characters", &md5)?;
            let bytes = std::fs::read(&path).ok()?;
            let filename = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
            let img = crate::assets::rasterize(filename, &bytes, 1.0).ok()?;
            let mut alpha = Vec::with_capacity((img.width * img.height) as usize);
            for px in img.pixels.as_chunks::<4>().0 {
                alpha.push(px[3]);
            }
            Some(Arc::new(AlphaMask {
                width: img.width,
                height: img.height,
                alpha,
            }))
        })();
        self.cache.insert(md5, computed.clone());
        computed
    }
}

// Geometry follows the original 1024 x 768 CSS layout:
// - topsection height 61.2vh = 470 px
// - stageframe width 70.57vh = 542 px starting at x = 241, stage content at
//   x = 333, y = 74 (480 x 360 stage)
// - toolbar buttons are 64 x 64, top = 5, at stageframe offsets
const STAGE_X: f32 = 287.0;
const STAGE_Y: f32 = 74.0;
/// Original `BlockSpecs.fontcolors` and `sizes` for text sprites.
const TEXT_COLORS: [&str; 10] = [
    "#c4281b", "#da8540", "#ffdd33", "#287f46", "#0d50ab", "#ff8ae9", "#8f56e3", "#f2f3f2",
    "#6d6e6c", "#1b2a34",
];
const TEXT_SIZES: [f32; 6] = [16.0, 24.0, 36.0, 48.0, 56.0, 72.0];
/// Visual glyph sizes of the original `.textuisize.t1..t6` classes.
const TEXT_SIZE_DISPLAY: [f32; 6] = [12.0, 16.0, 24.0, 36.0, 48.0, 56.0];
const SCRIPTS_H: f32 = 768.0 - SCRIPTS_Y;
const TOOL_TOP: f32 = 5.0;
const TOOL_SIZE: f32 = 64.0;
/// Sprite library: `#library { top: 9.38vh = 72 }`, card 29.95vh x 10.16vh.
const SPRITE_TOP: f32 = 72.0;
const SPRITE_LEFT: f32 = 18.0;
const SPRITE_STEP: f32 = 79.0;
const SPRITE_ON_W: f32 = 230.0;
const SPRITE_OFF_W: f32 = 178.0;
const SPRITE_H: f32 = 78.0;
/// Pages: `.pagescc { top: 2.60vh = 20 }`, card 145 x 109, margin-bottom 1.
const PAGE_TOP: f32 = 20.0;
const PAGE_LEFT: f32 = 828.0;
const PAGE_STEP: f32 = 110.0;
const PAGE_W: f32 = 145.0;
const PAGE_H: f32 = 109.0;
/// `.pagescc { height: 57.29vh = 440 }` inside the 162 px right panel.
const PAGE_VIEW_BOTTOM: f32 = PAGE_TOP + 440.0;

fn stage_rect() -> Rect {
    // `.stage.normal` outer border sits at (287, 74) 482 x 362; the 480 x 360
    // content origin is one pixel inside at (288, 75).
    gfx::vrect(STAGE_X + 1.0, STAGE_Y + 1.0, STAGE_WIDTH, STAGE_HEIGHT)
}

fn logo_rect() -> Rect {
    gfx::vrect(13.0, 1.0, 230.0, 63.0)
}
fn tool_rect(stageframe_offset: f32) -> Rect {
    // Stageframe starts at x = 241 in the original 1024-wide layout.
    gfx::vrect(241.0 + stageframe_offset, TOOL_TOP, TOOL_SIZE, TOOL_SIZE)
}
fn full_rect() -> Rect {
    tool_rect(38.0)
}
fn grid_rect() -> Rect {
    tool_rect(104.0)
}
fn bg_rect() -> Rect {
    tool_rect(225.0)
}
fn text_rect() -> Rect {
    tool_rect(291.0)
}
fn reset_rect() -> Rect {
    tool_rect(408.0)
}
fn go_rect() -> Rect {
    tool_rect(474.0)
}
fn left_panel() -> Rect {
    // Scrollable thumb area `.spritethumbs { max-height: 40.63vh = 312 }`.
    gfx::vrect(0.0, SPRITE_TOP, 270.0, 312.0)
}
fn right_panel() -> Rect {
    gfx::vrect(818.0, PAGE_TOP, 162.0, 440.0)
}
fn scripts_rect() -> Rect {
    gfx::vrect(0.0, SCRIPTS_Y, 1024.0, SCRIPTS_H)
}

/// Official `.picokeyboard`: fixed at the bottom right, 180 x 210 virtual px
/// (23.44vh x 27.34vh at 1024 x 768), 1vh from the right edge, top 71.61vh.
fn num_keypad_rect() -> Rect {
    let vh = 768.0 / 100.0;
    gfx::vrect(
        1024.0 - 1.0 * vh - 23.44 * vh,
        71.61 * vh,
        23.44 * vh,
        27.34 * vh,
    )
}

/// 3 columns x 4 rows of 52 x 40 keys inside `.insidekeyboard` (0.65vh
/// margin, 0.39vh key margin).
fn num_key_rect(i: usize) -> Rect {
    let vh = 768.0 / 100.0;
    let col = i % 3;
    let row = i / 3;
    let key_w = 6.77 * vh;
    let key_h = 5.21 * vh;
    let gap = 0.78 * vh;
    let x = num_keypad_rect().min.x + 0.65 * vh + 0.39 * vh + col as f32 * (key_w + gap);
    let y = num_keypad_rect().min.y + 0.65 * vh + 0.39 * vh + row as f32 * (key_h + gap);
    gfx::vrect(x, y, key_w, key_h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumKey {
    Digit(char),
    Minus,
    Space,
    Delete,
}

fn num_key_for_index(i: usize, minus_allowed: bool) -> NumKey {
    match i {
        0..=8 => NumKey::Digit(char::from_digit(i as u32 + 1, 10).unwrap_or('1')),
        9 => {
            if minus_allowed {
                NumKey::Minus
            } else {
                NumKey::Space
            }
        }
        10 => NumKey::Digit('0'),
        _ => NumKey::Delete,
    }
}
fn max_page_scroll(n: usize) -> f32 {
    (PAGE_TOP + (n + 1) as f32 * PAGE_STEP - PAGE_VIEW_BOTTOM).max(0.0)
}

struct FrameLayout {
    cells: Vec<PaletteCell>,
    /// (sprite id, full card rect, paint brush rect, delete button rect)
    sprite_cards: Vec<(String, Rect, Rect, Rect)>,
    add_sprite: Rect,
    /// (page index, card rect, delete button rect)
    page_cards: Vec<(usize, Rect, Rect)>,
    page_add: Rect,
    show_page_add: bool,
}

#[derive(Clone, Debug)]
struct DragState {
    stack: Vec<Block>,
    grab: (f32, f32),
    start_ptr: Pos2,
    moved: bool,
    from_palette: bool,
    origin: Option<(usize, Vec<usize>)>,
}

#[derive(Clone, Debug)]
struct HistoryEntry {
    data: crate::model::ProjectData,
    selected: Option<String>,
}

#[derive(Clone, Debug)]
struct HoldState {
    start_ptr: Pos2,
    started: Instant,
}

/// Short cloud burst shown when a script block is dragged out of the editor
/// and deleted (the official app removes it immediately with `cut.wav`).
struct Puff {
    pos: Pos2,
    started: Instant,
}

/// Active inline numeric edit opened from a `.numfield` argument. Mirrors the
/// official `activeFocus` / `editfirst` state used by `picokeyboard`.
#[derive(Clone, Debug)]
struct NumEdit {
    script: usize,
    path: Vec<usize>,
    buf: String,
    edit_first: bool,
    minus_allowed: bool,
    history: Option<HistoryEntry>,
}

#[derive(Clone, Debug)]
struct StagePress {
    sprite_id: String,
    start_ptr: Pos2,
    start_x: f32,
    start_y: f32,
    start_fontsize: f32,
    start_text_size: (f32, f32),
    resize_text: bool,
    moved: bool,
    press_at: Instant,
}

#[derive(Clone, Debug)]
struct ValueModal {
    script: usize,
    path: Vec<usize>,
    is_text: bool,
    title: String,
    hint: String,
    buf: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopupKind {
    Message,
    Speed,
    Page,
    UserSound,
}

#[derive(Clone, Debug)]
struct ParamPopup {
    script: usize,
    path: Vec<usize>,
    kind: PopupKind,
    anchor: Rect,
}

#[derive(Clone, Debug)]
struct RecordTrim {
    samples: Vec<f32>,
    sample_rate: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextMenu {
    None,
    Size,
    Color,
}

/// Inline on-canvas text editor (original `form.activetextbox` textbox).
struct TextEditorState {
    sprite_id: String,
    buf: String,
    color: String,
    fontsize: f32,
    original_text: String,
    original_color: String,
    original_fontsize: f32,
    original_y: f32,
    original_text_start: f32,
    is_new: bool,
    menu: TextMenu,
    history: Option<HistoryEntry>,
    focus_ready: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
enum ConfirmKind {
    DeleteSprite(String),
}

#[derive(Clone, Debug)]
struct ConfirmState {
    kind: ConfirmKind,
    title: String,
    message: String,
}

pub struct EditorState {
    pub project_id: String,
    pub editable: bool,
    pub project: Project,
    runtime: Runtime,
    accumulator: f32,
    last_frame: Instant,
    selected: Option<String>,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    pending_history: Option<HistoryEntry>,
    shake_mode: bool,
    /// Sprite id whose on-stage delete badge is showing after a long press.
    stage_shake: Option<String>,
    /// Page reorder drag: (source index, press pos, current pos).
    page_drag: Option<(usize, Pos2, Pos2)>,
    hold: Option<HoldState>,
    category: usize,
    show_grid: bool,
    fullscreen: bool,
    dirty: bool,
    sprite_scroll: f32,
    page_scroll: f32,
    script_scroll: f32,
    script_scroll_x: f32,
    /// Background pan drag: (press pos, start scroll_x, start scroll_y).
    script_pan: Option<(Pos2, f32, f32)>,
    drag: Option<DragState>,
    stage_press: Option<StagePress>,
    last_click: Option<(Instant, String)>,
    param_popup: Option<ParamPopup>,
    value_modal: Option<ValueModal>,
    text_editor: Option<TextEditorState>,
    confirm: Option<ConfirmState>,
    library: Option<LibraryModal>,
    paint: Option<PaintSession>,
    record: bool,
    record_trim: Option<RecordTrim>,
    notice: Option<(String, Instant)>,
    last_save: Instant,
    save_error: Option<String>,
    /// Swallow a duplicate mouse-release frame immediately after an overlay
    /// (paint/library/modal) closes, so the same click cannot also activate an
    /// editor hotspot underneath (for example the project-info corner under
    /// paint's green check mark).
    ignore_release: bool,
    swallow_release: bool,
    /// Active palette block-help balloon: (anchor cell rect, localized text, shown_at).
    palette_help: Option<(Rect, String, Instant)>,
    /// Long-press state on a palette cell and the shaking recorded-sound cell.
    palette_hold: Option<(usize, Pos2, Instant)>,
    palette_shake: Option<usize>,
    /// Threads detached while a stage sprite is being dragged.
    paused_threads: Vec<crate::engine::Thread>,
    /// Playback handle for the record dialog's preview button.
    record_play: Option<u64>,
    /// Brief copy-target highlight on a sprite card: (sprite id, first shown).
    sprite_flash: Option<(String, Instant)>,
    /// Dragging a sprite card toward a page thumbnail: (sprite id, start, cur).
    sprite_drag: Option<(String, Pos2, Pos2)>,
    /// Brief copy-target highlight on a page card: (page index, first shown).
    page_flash: Option<(usize, Instant)>,
    /// Cached live page snapshots for the pages panel.
    page_thumbs: Vec<egui::TextureHandle>,
    page_thumb_hashes: Vec<u64>,
    puffs: Vec<Puff>,
    num_edit: Option<NumEdit>,
}

impl EditorState {
    pub fn new(
        project_id: String,
        project: Project,
        media: &MediaLibrary,
        store: &AppStore,
        assets: &Path,
        audio: Rc<RefCell<AppAudio>>,
    ) -> Self {
        Self::new_with_mode(project_id, project, media, store, assets, audio, true)
    }

    pub fn new_look(
        project_id: String,
        project: Project,
        media: &MediaLibrary,
        store: &AppStore,
        assets: &Path,
        audio: Rc<RefCell<AppAudio>>,
    ) -> Self {
        Self::new_with_mode(project_id, project, media, store, assets, audio, false)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_mode(
        project_id: String,
        mut project: Project,
        _media: &MediaLibrary,
        _store: &AppStore,
        _assets: &Path,
        audio: Rc<RefCell<AppAudio>>,
        editable: bool,
    ) -> Self {
        // Reflow loaded scripts with the official dock rules.  This keeps
        // projects saved by earlier builds (where a repeat block after a
        // normal block was 16 px too low, or nested repeats used the wrong
        // incoming-dock height) visually aligned without requiring an edit.
        for page in project.data.pages.iter_mut() {
            for sprite in page.sprites.iter_mut() {
                for script in sprite.scripts.iter_mut() {
                    blocks_ui::normalize_sequence(script);
                }
            }
        }
        let mut runtime = Runtime::with_audio(Box::new(SharedAppAudio(audio)));
        runtime.set_mask_provider(Box::new(StoreMaskProvider {
            store: _store.clone(),
            project_id: project_id.clone(),
            cache: HashMap::new(),
        }));
        let selected = project
            .page()
            .last_sprite
            .clone()
            .filter(|id| project.page().sprite(id).is_some())
            .or_else(|| project.page().sprites.first().map(|s| s.id.clone()));
        let mut ed = Self {
            project_id,
            editable,
            project,
            runtime,
            accumulator: 0.0,
            last_frame: Instant::now(),
            selected,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pending_history: None,
            shake_mode: false,
            stage_shake: None,
            page_drag: None,
            hold: None,
            category: 1,
            show_grid: false,
            fullscreen: false,
            dirty: false,
            sprite_scroll: 0.0,
            page_scroll: 0.0,
            script_scroll: 0.0,
            script_scroll_x: 0.0,
            script_pan: None,
            drag: None,
            stage_press: None,
            last_click: None,
            param_popup: None,
            value_modal: None,
            text_editor: None,
            confirm: None,
            library: None,
            paint: None,
            record: false,
            record_trim: None,
            notice: None,
            last_save: Instant::now(),
            save_error: None,
            ignore_release: false,
            swallow_release: false,
            palette_help: None,
            palette_hold: None,
            palette_shake: None,
            paused_threads: Vec::new(),
            record_play: None,
            sprite_flash: None,
            sprite_drag: None,
            page_flash: None,
            page_thumbs: Vec::new(),
            page_thumb_hashes: Vec::new(),
            puffs: Vec::new(),
            num_edit: None,
        };
        ed.ensure_selected();
        ed
    }

    /// Development helper for GPU/performance QA: start the current page's
    /// green-flag scripts immediately after opening a sample.
    pub(crate) fn qa_run_green_flag(&mut self) {
        self.runtime.run_green_flag(&mut self.project);
    }

    pub fn save_if_dirty(&mut self, store: &AppStore) -> Result<(), String> {
        if !self.editable {
            return Ok(());
        }
        if self.dirty {
            self.save_now(store)
        } else {
            Ok(())
        }
    }

    /// Stop the runtime and persist any unsaved edits. Called when leaving the
    /// editor, returning to the lobby, or closing the application.
    pub fn shutdown(&mut self, store: &AppStore) -> Result<(), String> {
        self.runtime.stop_all(&mut self.project);
        self.save_if_dirty(store)
    }

    pub fn save_now(&mut self, store: &AppStore) -> Result<(), String> {
        if !self.editable {
            self.dirty = false;
            return Ok(());
        }
        match store.save_project(&self.project_id, &mut self.project) {
            Ok(()) => {
                self.dirty = false;
                self.save_error = None;
                Ok(())
            }
            Err(e) => {
                self.save_error = Some(e.clone());
                Err(e)
            }
        }
    }

    fn flash(&mut self, msg: impl Into<String>) {
        self.notice = Some((msg.into(), Instant::now()));
    }

    /// Official BlockSpecs.blockDesc localized help text for a palette block.
    fn block_description(&self, kind: BlockKind, arg: &Arg, env: &UiEnv) -> String {
        let locale = env.store.current_locale();
        let map = env.store.locale_strings(&locale);
        let key = match kind {
            BlockKind::OnFlag => "BLOCK_DESC_GREEN_FLAG",
            BlockKind::OnClick => "BLOCK_DESC_ON_TAP",
            BlockKind::OnTouch => "BLOCK_DESC_ON_BUMP",
            BlockKind::OnMessage | BlockKind::Message => "BLOCK_DESC_ON_MESSAGE",
            BlockKind::Repeat => "BLOCK_DESC_REPEAT",
            BlockKind::Forward => "BLOCK_DESC_MOVE_RIGHT",
            BlockKind::Back => "BLOCK_DESC_MOVE_LEFT",
            BlockKind::Up => "BLOCK_DESC_MOVE_UP",
            BlockKind::Down => "BLOCK_DESC_MOVE_DOWN",
            BlockKind::Home => "BLOCK_DESC_GO_HOME",
            BlockKind::Left => "BLOCK_DESC_TURN_LEFT",
            BlockKind::Right => "BLOCK_DESC_TURN_RIGHT",
            BlockKind::Hop => "BLOCK_DESC_HOP",
            BlockKind::Wait => "BLOCK_DESC_WAIT",
            BlockKind::SetSpeed => "BLOCK_DESC_SET_SPEED",
            BlockKind::StopMine => "BLOCK_DESC_STOP",
            BlockKind::Say => "BLOCK_DESC_SAY",
            BlockKind::Show => "BLOCK_DESC_SHOW",
            BlockKind::Hide => "BLOCK_DESC_HIDE",
            BlockKind::Grow => "BLOCK_DESC_GROW",
            BlockKind::Shrink => "BLOCK_DESC_SHRINK",
            BlockKind::Same => "BLOCK_DESC_RESET_SIZE",
            BlockKind::PlaySnd => "BLOCK_DESC_PLAY_SOUND",
            BlockKind::PlayUserSnd => "BLOCK_DESC_PLAY_RECORDED_SOUND",
            BlockKind::EndStack => "BLOCK_DESC_END",
            BlockKind::Forever => "BLOCK_DESC_REPEAT_FOREVER",
            BlockKind::GotoPage => "BLOCK_DESC_GO_TO_PAGE",
            _ => "",
        };
        if kind == BlockKind::Message {
            let template = map
                .get("BLOCK_DESC_SEND_MESSAGE")
                .cloned()
                .unwrap_or_else(|| "SEND {COLOR} START MESSAGE".into());
            let color_name = match arg {
                Arg::Str(s) => s.to_ascii_uppercase(),
                _ => "ORANGE".into(),
            };
            let color = map
                .get(&format!("BLOCK_DESC_MESSAGE_COLOR_{color_name}"))
                .cloned()
                .unwrap_or_else(|| "Orange".into());
            return template.replace("{COLOR}", &color);
        }
        let Some(template) = map.get(key) else {
            return String::new();
        };
        let char_name = self
            .selected_sprite()
            .map(|s| {
                if s.is_text() {
                    s.text
                        .as_ref()
                        .map(|t| t.text.clone())
                        .unwrap_or_else(|| s.name.clone())
                } else {
                    s.name.clone()
                }
            })
            .unwrap_or_default();
        let mut out = template.replace("{CHARACTER_NAME}", &char_name);
        let color = map
            .get("BLOCK_DESC_MESSAGE_COLOR_ORANGE")
            .cloned()
            .unwrap_or_else(|| "Orange".into());
        out = out.replace("{COLOR}", &color);
        out = out.replace(
            "{SOUND_NAME}",
            &map.get("BLOCK_DESC_PLAY_SOUND_POP")
                .cloned()
                .unwrap_or_else(|| "pop".into()),
        );
        let page = match arg {
            Arg::Num(n) => format!("{}", (*n as i64) + 1),
            Arg::Str(s) => s.clone(),
            _ => String::new(),
        };
        out = out.replace("{PAGE}", &page);
        out
    }

    /// Official Palette.removeSound: remove a recorded sound, rewrite scripts
    /// so playusersnd indices stay valid, and record undo.
    fn delete_recorded_sound(&mut self, idx: usize, env: &mut UiEnv) {
        let before = self.capture_history();
        let sid = self.selected_id();
        let mut changed = false;
        if let Some(sid) = sid {
            if let Some(spr) = self.project.page_mut().sprite_mut(&sid) {
                if idx < spr.sounds.len() {
                    spr.sounds.remove(idx);
                    changed = true;
                }
                fn fix(blocks: &mut Vec<Block>, idx: usize) {
                    blocks.retain_mut(|b| {
                        let mut kill = false;
                        if b.kind == BlockKind::PlayUserSnd {
                            let n = match &b.arg {
                                Arg::Num(n) => *n as usize,
                                Arg::Str(s) => s.parse::<usize>().unwrap_or(usize::MAX),
                                _ => usize::MAX,
                            };
                            if n == idx {
                                kill = true;
                            } else if n > idx && n != usize::MAX {
                                b.arg = Arg::Num((n - 1) as f64);
                            }
                        }
                        fix(&mut b.inside, idx);
                        !kill
                    });
                }
                for script in &mut spr.scripts {
                    fix(script, idx);
                }
                spr.scripts.retain(|s| !s.is_empty());
            }
        }
        if changed {
            if let Some(before) = before {
                self.commit_history(before);
            }
            self.mark_dirty();
            self.category = 3;
            env.play_ui_sound("cut.wav");
        }
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.last_save = Instant::now();
    }

    fn capture_history(&self) -> Option<HistoryEntry> {
        Some(HistoryEntry {
            data: self.project.data.clone(),
            selected: self.selected.clone(),
        })
    }

    fn commit_history(&mut self, before: HistoryEntry) {
        if self.project.data == before.data {
            return;
        }
        self.undo_stack.push(before);
        if self.undo_stack.len() > 80 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo_scripts(&mut self) -> bool {
        let Some(mut entry) = self.undo_stack.pop() else {
            return false;
        };
        let redo = HistoryEntry {
            data: self.project.data.clone(),
            selected: self.selected.clone(),
        };
        std::mem::swap(&mut self.project.data, &mut entry.data);
        self.selected = entry.selected;
        self.redo_stack.push(redo);
        self.ensure_selected();
        self.runtime.stop_all(&mut self.project);
        self.param_popup = None;
        self.mark_dirty();
        true
    }

    fn redo_scripts(&mut self) -> bool {
        let Some(mut entry) = self.redo_stack.pop() else {
            return false;
        };
        let undo = HistoryEntry {
            data: self.project.data.clone(),
            selected: self.selected.clone(),
        };
        std::mem::swap(&mut self.project.data, &mut entry.data);
        self.selected = entry.selected;
        self.undo_stack.push(undo);
        self.ensure_selected();
        self.runtime.stop_all(&mut self.project);
        self.param_popup = None;
        self.mark_dirty();
        true
    }

    fn delete_sprite_id(&mut self, sid: &str) {
        let before = self.capture_history();
        let page = self.project.page_mut();
        if page.sprites.len() > 1 {
            page.sprites.retain(|s| s.id != sid);
            if page.last_sprite.as_deref() == Some(sid) {
                page.last_sprite = page.sprites.first().map(|s| s.id.clone());
            }
            if self.selected.as_deref() == Some(sid) {
                self.selected = None;
            }
            self.runtime.stop_all(&mut self.project);
            self.ensure_selected();
            if let Some(before) = before {
                self.commit_history(before);
            }
            self.mark_dirty();
        }
    }

    fn delete_page_idx(&mut self, idx: usize) {
        if idx < self.project.data.pages.len() {
            let before = self.capture_history();
            self.runtime.stop_all(&mut self.project);
            self.project.delete_page(idx);
            self.page_scroll = self
                .page_scroll
                .clamp(0.0, max_page_scroll(self.project.data.pages.len()));
            self.selected = None;
            self.ensure_selected();
            self.param_popup = None;
            if let Some(before) = before {
                self.commit_history(before);
            }
            self.mark_dirty();
        }
    }

    /// Wobble offset used while the original long-press "shuffle" mode is
    /// active (cards shake and every card exposes its delete X).
    fn shake_offset(&self, i: usize) -> (f32, f32) {
        if !self.shake_mode {
            return (0.0, 0.0);
        }
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f32())
            .unwrap_or(0.0);
        let a = t * 33.0 + i as f32 * 1.7;
        (a.sin() * 2.2, (t * 27.0 + i as f32).cos() * 1.2)
    }

    fn selected_id(&self) -> Option<String> {
        self.selected.clone()
    }

    fn selected_sprite(&self) -> Option<&Sprite> {
        self.selected
            .as_ref()
            .and_then(|id| self.project.page().sprite(id))
    }

    fn ensure_selected(&mut self) {
        let page = self.project.page();
        let valid = self
            .selected
            .as_ref()
            .map(|id| page.sprite(id).is_some())
            .unwrap_or(false);
        if !valid {
            self.selected = page
                .last_sprite
                .clone()
                .filter(|id| page.sprite(id).is_some())
                .or_else(|| page.sprites.first().map(|s| s.id.clone()));
        }
    }

    fn select_sprite(&mut self, id: Option<String>) {
        if let Some(sid) = &id {
            self.project.page_mut().last_sprite = Some(sid.clone());
        }
        self.selected = id;
        self.param_popup = None;
    }

    /// Schedule the next frame only while something is animating or a timer
    /// needs to fire. When idle this returns None so egui stops redrawing and
    /// the GPU stays asleep until the next input event.
    pub(crate) fn next_repaint_after(&self) -> Option<Duration> {
        let mut delay: Option<Duration> = None;
        let mut set = |d: Duration| {
            delay = Some(delay.map_or(d, |cur: Duration| cur.min(d)));
        };
        // The official engine ticks on a 32 ms interval (~31 fps). Only
        // repaint at that cadence while scripts run or timed UI animations
        // are active; do not burn 60 fps on static or waiting states.
        if !self.runtime.inactive() {
            set(Duration::from_millis(32));
        }
        if self.record || self.shake_mode {
            set(Duration::from_millis(33));
        }
        if let Some((_, _, at)) = &self.palette_hold {
            let elapsed = at.elapsed();
            if elapsed < Duration::from_millis(500) {
                set(Duration::from_millis(500) - elapsed);
            }
        }
        if let Some(st) = &self.stage_press {
            if !st.moved && !st.resize_text {
                let elapsed = st.press_at.elapsed();
                if elapsed < Duration::from_millis(500) {
                    set(Duration::from_millis(500) - elapsed);
                }
            }
        }
        if let Some(hold) = &self.hold {
            let elapsed = hold.started.elapsed();
            if elapsed < Duration::from_millis(480) {
                set(Duration::from_millis(480) - elapsed);
            }
        }
        if let Some((_, _, at)) = &self.palette_help {
            let elapsed = at.elapsed();
            if elapsed < Duration::from_millis(2000) {
                set(Duration::from_millis(2000) - elapsed);
            }
        }
        if let Some((_, at)) = &self.sprite_flash {
            let elapsed = at.elapsed();
            if elapsed < Duration::from_millis(300) {
                set(Duration::from_millis(300) - elapsed);
            }
        }
        if let Some((_, at)) = &self.page_flash {
            let elapsed = at.elapsed();
            if elapsed < Duration::from_millis(300) {
                set(Duration::from_millis(300) - elapsed);
            }
        }
        if let Some((_, at)) = &self.notice {
            let elapsed = at.elapsed();
            let life = Duration::from_millis(3400);
            if elapsed < life {
                set(life - elapsed);
            }
        }
        for puff in &self.puffs {
            let elapsed = puff.started.elapsed();
            let life = Duration::from_millis(340);
            if elapsed < life {
                set(life - elapsed);
            }
        }
        if self.dirty && !self.is_busy() && !self.record {
            let elapsed = self.last_save.elapsed();
            let life = Duration::from_secs(30);
            if elapsed < life {
                set(life - elapsed);
            } else {
                set(Duration::ZERO);
            }
        }
        delay
    }

    fn is_busy(&self) -> bool {
        self.paint.is_some()
            || self.library.is_some()
            || self.record
            || self.text_editor.is_some()
            || self.confirm.is_some()
            || self.value_modal.is_some()
            || self.param_popup.is_some()
    }

    // -----------------------------------------------------------------
    // Layout
    // -----------------------------------------------------------------

    fn build_layout(&self, media: &MediaLibrary) -> FrameLayout {
        let page = self.project.page();
        let sprite = self.selected_sprite();
        let items = palette_items(
            self.category,
            sprite,
            &self.project.data.pages,
            &self.project.data.current_page,
            media,
        );
        let (cells, _) = layout_palette(&items);

        let mut sprite_cards = Vec::new();
        let mut si = 0usize;
        for spr in &page.sprites {
            if spr.kind == SpriteType::Text {
                continue;
            }
            let y = SPRITE_TOP + si as f32 * SPRITE_STEP - self.sprite_scroll;
            let selected = self.selected.as_deref() == Some(spr.id.as_str());
            let w = if selected { SPRITE_ON_W } else { SPRITE_OFF_W };
            let card = gfx::vrect(SPRITE_LEFT, y, w, SPRITE_H);
            // `.brush { top: 1.30vh=10; left: 21.75vh=167; 7.03vh=54 }`
            let paint = gfx::vrect(SPRITE_LEFT + 167.0, y + 10.0, 54.0, 54.0);
            // Delete X (original `closeit.svg` 45 x 44) appears at the card's
            // top-left corner only on hover / long-press.
            let del = gfx::vrect(SPRITE_LEFT - 6.0, y - 6.0, 45.0, 44.0);
            sprite_cards.push((spr.id.clone(), card, paint, del));
            si += 1;
        }
        let add_sprite = if self.editable {
            gfx::vrect(
                SPRITE_LEFT,
                SPRITE_TOP + sprite_cards.len() as f32 * SPRITE_STEP - self.sprite_scroll,
                SPRITE_OFF_W,
                SPRITE_H,
            )
        } else {
            Rect::NOTHING
        };

        let page_scroll = self
            .page_scroll
            .clamp(0.0, max_page_scroll(self.project.data.pages.len()));
        let n_pages = self.project.data.pages.len();
        let mut page_cards = Vec::new();
        for i in 0..n_pages {
            let y = PAGE_TOP + i as f32 * PAGE_STEP - page_scroll;
            let card = gfx::vrect(PAGE_LEFT, y, PAGE_W, PAGE_H);
            let del = gfx::vrect(PAGE_LEFT - 4.0, y - 4.0, 45.0, 44.0);
            page_cards.push((i, card, del));
        }
        // Original shows the add-page card while there are at most 3 pages.
        let show_page_add = n_pages <= 3 && self.editable;
        let page_add = if show_page_add {
            gfx::vrect(
                PAGE_LEFT,
                PAGE_TOP + n_pages as f32 * PAGE_STEP - page_scroll,
                PAGE_W,
                PAGE_H,
            )
        } else {
            Rect::NOTHING
        };

        FrameLayout {
            cells,
            sprite_cards,
            add_sprite,
            page_cards,
            page_add,
            show_page_add,
        }
    }

    // -----------------------------------------------------------------
    // Main UI entry
    // -----------------------------------------------------------------

    pub fn ui(
        &mut self,
        _ui: &mut egui::Ui,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        _response: &egui::Response,
        env: &mut UiEnv,
    ) -> AppAction {
        let now = Instant::now();
        let dt = (now.duration_since(self.last_frame).as_secs_f32()).clamp(0.0, 0.12);
        self.last_frame = now;

        // Advance the ScratchJr runtime in 32 ms ticks.
        if self.paint.is_none() {
            self.runtime
                .update(&mut self.project, &mut self.accumulator, dt);
            self.ensure_selected();
        }

        let busy = self.is_busy();
        let mut action = AppAction::None;
        if self.fullscreen {
            // Presentation mode (official ScratchJr.inFullscreen).
            self.draw_presentation(painter, view, input, env);
            if let Some((_, _, at)) = &self.palette_help {
                let _ = at;
            }
            if !busy {
                action = self.handle_presentation_input(painter, view, input, env);
            }
        } else {
            let layout = self.build_layout(env.media);
            self.draw_base(painter, view, input, env, &layout);
            if busy {
                self.render_active_overlay(painter, view, input, env);
            } else {
                action = self.handle_base_input(painter, view, input, env, &layout);
            }
        }

        // Palette block help balloon closes automatically after 2000 ms.
        if let Some((_, _, at)) = &self.palette_help {
            if at.elapsed() >= Duration::from_millis(2000) {
                self.palette_help = None;
            }
        }
        self.draw_notice(painter, view);

        // Official ScratchJr.autoSaveInterval = 30000 ms (wall-clock based so
        // idle windows do not need continuous frame updates).
        if self.dirty && !busy && !self.record && self.last_save.elapsed().as_secs_f32() > 30.0 {
            self.last_save = Instant::now();
            if let Err(e) = self.save_now(env.store) {
                self.flash(format!("Autosave failed: {e}"));
            }
        }
        action
    }

    // -----------------------------------------------------------------
    // Presentation / full-screen mode
    // -----------------------------------------------------------------

    fn presentation_stage_rect() -> Rect {
        let scale = (((1024.0 - 136.0) / STAGE_WIDTH).min(768.0 / STAGE_HEIGHT)).min(2.1333);
        let dx = (((1024.0 - STAGE_WIDTH * scale) / 2.0) as i32) as f32;
        let dy = (((768.0 - STAGE_HEIGHT * scale) / 2.0) as i32) as f32;
        gfx::vrect(dx, dy, STAGE_WIDTH * scale, STAGE_HEIGHT * scale)
    }

    fn draw_presentation(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        painter.rect_filled(view.canvas_rect(), 0.0, Color32::BLACK);
        let sr = Self::presentation_stage_rect();
        let stage_scale = sr.width() / STAGE_WIDTH;
        let pview = View {
            origin: view.pt(sr.min.x, sr.min.y),
            scale: view.scale * stage_scale,
        };
        // Draw in native 480x360 logical coordinates through a scaled view.
        stage::draw_stage(
            painter,
            pview,
            env,
            &self.project_id,
            &self.project,
            &self.runtime,
            gfx::vrect(0.0, 0.0, STAGE_WIDTH, STAGE_HEIGHT),
            self.show_grid,
            None,
            None,
        );
        let border = view.rect(sr.min.x - 1.5, sr.min.y - 1.5, sr.width() + 3.0, sr.height() + 3.0);
        painter.rect_stroke(
            border,
            0.0,
            egui::Stroke::new(2.0 * view.scale, Color32::BLACK),
            egui::StrokeKind::Inside,
        );

        let ptr = input.ptr;
        let down = input.down;
        let full_r = gfx::vrect(0.0, 0.0, 64.0, 64.0);
        let go_r = gfx::vrect(1024.0 - 64.0, 0.0, 64.0, 64.0);
        let _ = env.draw_builtin(painter, view, "assets/ui/fullOn2.svg", 0.0, 0.0, 64.0, 64.0, Color32::WHITE);
        let go_pressed = down && ptr.map(|p| gfx::hit(go_r, p)).unwrap_or(false);
        let go_asset = if self.runtime.inactive() {
            if go_pressed { "assets/ui/goPressed.svg" } else { "assets/ui/go.svg" }
        } else if go_pressed {
            "assets/ui/stopPressed1.svg"
        } else {
            "assets/ui/stop1.svg"
        };
        let _ = env.draw_builtin(painter, view, go_asset, go_r.min.x, go_r.min.y, 64.0, 64.0, Color32::WHITE);
        let _ = full_r;

        let cur = self.project.data.current_page_index();
        let n = self.project.data.pages.len();
        let next_r = gfx::vrect(1024.0 - 8.0 - 50.0, 768.0 - 10.0 - 50.0, 50.0, 50.0);
        let prev_r = gfx::vrect(10.0, 768.0 - 10.0 - 50.0, 50.0, 50.0);
        if cur < n.saturating_sub(1) {
            let pressed = down && ptr.map(|p| gfx::hit(next_r, p)).unwrap_or(false);
            let asset = if pressed { "assets/ui/nextpagePressed.svg" } else { "assets/ui/nextpage.svg" };
            let _ = env.draw_builtin(painter, view, asset, next_r.min.x, next_r.min.y, 50.0, 50.0, Color32::WHITE);
        }
        if cur > 0 {
            let pressed = down && ptr.map(|p| gfx::hit(prev_r, p)).unwrap_or(false);
            let asset = if pressed { "assets/ui/prevpagePressed.svg" } else { "assets/ui/prevpage.svg" };
            let _ = env.draw_builtin(painter, view, asset, prev_r.min.x, prev_r.min.y, 50.0, 50.0, Color32::WHITE);
        }
    }

    fn handle_presentation_input(
        &mut self,
        _painter: &Painter,
        _view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) -> AppAction {
        let ptr = input.ptr;
        let full_r = gfx::vrect(0.0, 0.0, 64.0, 64.0);
        let go_r = gfx::vrect(1024.0 - 64.0, 0.0, 64.0, 64.0);
        let next_r = gfx::vrect(1024.0 - 58.0, 708.0, 50.0, 50.0);
        let prev_r = gfx::vrect(10.0, 708.0, 50.0, 50.0);
        let cur = self.project.data.current_page_index();
        let n = self.project.data.pages.len();
        if input.key_pressed(Key::Escape) && input.released {
            self.fullscreen = false;
            env.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            return AppAction::None;
        }
        if input.released {
            let Some(p) = ptr else {
                return AppAction::None;
            };
            if gfx::hit(full_r, p) {
                self.fullscreen = false;
                env.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                env.play_ui_sound("tap.wav");
            } else if gfx::hit(go_r, p) {
                if self.runtime.inactive() {
                    self.runtime.run_green_flag(&mut self.project);
                    self.accumulator = 0.0;
                    env.play_ui_sound("keydown.wav");
                } else {
                    self.runtime.stop_all(&mut self.project);
                    self.accumulator = 0.0;
                    env.play_ui_sound("keyup.wav");
                }
            } else if gfx::hit(next_r, p) && cur + 1 < n {
                self.runtime.stop_all(&mut self.project);
                self.project.data.switch_page(cur + 1);
                self.selected = None;
                self.ensure_selected();
                env.play_ui_sound("tap.wav");
            } else if gfx::hit(prev_r, p) && cur > 0 {
                self.runtime.stop_all(&mut self.project);
                self.project.data.switch_page(cur - 1);
                self.selected = None;
                self.ensure_selected();
                env.play_ui_sound("tap.wav");
            } else if gfx::hit(Self::presentation_stage_rect(), p) {
                let sr = Self::presentation_stage_rect();
                let sc = sr.width() / STAGE_WIDTH;
                let lp = egui::pos2((p.x - sr.min.x) / sc, (p.y - sr.min.y) / sc);
                if let Some(idx) = stage::hit_sprite(
                    &self.project,
                    &self.project_id,
                    env.store,
                    gfx::vrect(0.0, 0.0, STAGE_WIDTH, STAGE_HEIGHT),
                    lp,
                ) {
                    let sid = self.project.page().sprites[idx].id.clone();
                    self.runtime.sprite_clicked(&mut self.project, &sid);
                }
            }
        }
        AppAction::None
    }

    // -----------------------------------------------------------------
    // Base drawing
    // -----------------------------------------------------------------

    fn draw_base(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        layout: &FrameLayout,
    ) {
        let pointer = input.ptr;
        // Warm top artwork (stripes and wooden frame) 1024 x 470.
        if !env.draw_builtin(
            painter,
            view,
            "assets/ui/backgrounds.png",
            0.0,
            0.0,
            1024.0,
            470.0,
            Color32::WHITE,
        ) {
            gfx::rect(
                painter,
                view,
                0.0,
                0.0,
                1024.0,
                470.0,
                Color32::from_rgb(247, 238, 222),
                None,
            );
        }
        // Scripts workspace is a plain white sheet under the papercut edge.
        painter.rect_filled(
            view.rect(0.0, SCRIPTS_Y, 1024.0, SCRIPTS_H),
            0.0,
            Color32::WHITE,
        );

        // Grey line-art watermark of the selected character in the workspace
        // (original `SVGTools.getWatermark(svg, '#B3B3B3')`, 145 x 145 at
        // left: 3.26vh=25, top: 2.60vh=20 inside the scripts pane).
        self.draw_workspace_watermark(painter, view, env);

        // Top-left ScratchJr logo plus orange Home button (`fliplogo.svg`
        // 230 x 63 at left 13, top 1); pressed artwork while held.
        let logo_hover = pointer.map(|p| gfx::hit(logo_rect(), p)).unwrap_or(false);
        let logo_asset = if logo_hover && input.down {
            "assets/ui/fliplogoPressed.svg"
        } else {
            "assets/ui/fliplogo.svg"
        };
        if !env.draw_builtin(
            painter,
            view,
            logo_asset,
            13.0,
            1.0,
            230.0,
            63.0,
            Color32::WHITE,
        ) {
            let _ = env.draw_builtin(
                painter,
                view,
                "assets/lobby/scratchJrlogo.svg",
                24.0,
                8.0,
                148.0,
                54.0,
                Color32::WHITE,
            );
        }

        // Toolbar: 64 x 64 icons with official :active artwork and no hover
        // highlight.  In look/sample mode add-text and change-background are
        // omitted (official UI.stageArea gates them on isEditable()).
        let down = input.down;
        let pressed_on = |r: Rect| down && pointer.map(|p| gfx::hit(r, p)).unwrap_or(false);
        let full_asset = if self.fullscreen {
            "assets/ui/fullOn2.svg"
        } else {
            "assets/ui/fullOff2.svg"
        };
        let _ = env.draw_builtin(
            painter,
            view,
            full_asset,
            full_rect().min.x,
            TOOL_TOP,
            TOOL_SIZE,
            TOOL_SIZE,
            Color32::WHITE,
        );
        // Button class `off` means grid hidden and shows gridOn.svg (action icon).
        let grid_asset = if self.show_grid {
            "assets/ui/gridOff.svg"
        } else {
            "assets/ui/gridOn.svg"
        };
        let _ = env.draw_builtin(
            painter,
            view,
            grid_asset,
            grid_rect().min.x,
            TOOL_TOP,
            TOOL_SIZE,
            TOOL_SIZE,
            Color32::WHITE,
        );
        if self.editable {
            let bg_asset = if pressed_on(bg_rect()) {
                "assets/ui/scenePressed1.svg"
            } else {
                "assets/ui/scene1.svg"
            };
            let _ = env.draw_builtin(
                painter,
                view,
                bg_asset,
                bg_rect().min.x,
                TOOL_TOP,
                TOOL_SIZE,
                TOOL_SIZE,
                Color32::WHITE,
            );
            let text_asset = if pressed_on(text_rect()) {
                "assets/ui/addTextPressed.svg"
            } else {
                "assets/ui/addText.svg"
            };
            let _ = env.draw_builtin(
                painter,
                view,
                text_asset,
                text_rect().min.x,
                TOOL_TOP,
                TOOL_SIZE,
                TOOL_SIZE,
                Color32::WHITE,
            );
        }
        let reset_asset = if pressed_on(reset_rect()) {
            "assets/ui/resetAllPressed.svg"
        } else {
            "assets/ui/resetAll.svg"
        };
        let _ = env.draw_builtin(
            painter,
            view,
            reset_asset,
            reset_rect().min.x,
            TOOL_TOP,
            TOOL_SIZE,
            TOOL_SIZE,
            Color32::WHITE,
        );
        let go_pressed = pressed_on(go_rect());
        let go_asset = if self.runtime.inactive() {
            if go_pressed { "assets/ui/goPressed.svg" } else { "assets/ui/go.svg" }
        } else if go_pressed {
            "assets/ui/stopPressed1.svg"
        } else {
            "assets/ui/stop1.svg"
        };
        let _ = env.draw_builtin(
            painter,
            view,
            go_asset,
            go_rect().min.x,
            TOOL_TOP,
            TOOL_SIZE,
            TOOL_SIZE,
            Color32::WHITE,
        );

        // Stage (white with thin grey border).
        stage::draw_stage(
            painter,
            view,
            env,
            &self.project_id,
            &self.project,
            &self.runtime,
            stage_rect(),
            self.show_grid,
            self.selected.as_deref(),
            self.text_editor.as_ref().map(|t| t.sprite_id.as_str()),
        );
        if let Some(sid) = &self.stage_shake {
            if self.shake_mode {
                if let Some(spr) = self.project.page().sprite(sid) {
                    let st_r = stage_rect();
                    let cx = st_r.min.x + spr.x;
                    let cy = st_r.min.y + spr.y;
                    let left = (cx - spr.w * spr.scale * 0.5).max(st_r.min.x);
                    let top = (cy - spr.h * spr.scale * 0.5).max(st_r.min.y);
                    let _ = env.draw_builtin(
                        painter,
                        view,
                        "assets/ui/closeit.svg",
                        left,
                        top,
                        45.0,
                        44.0,
                        Color32::WHITE,
                    );
                }
            }
        }

        self.draw_left_panel(painter, view, input, env, layout);
        self.draw_pages_panel(painter, view, input, env, layout);

        // Floating sprite artwork while dragging a card toward the pages.
        if let Some((sid, start, cur)) = self.sprite_drag.clone() {
            let dist = ((cur.x - start.x).powi(2) + (cur.y - start.y).powi(2)).sqrt();
            if dist > 8.0 {
                if let Some(spr) = self.project.page().sprite(&sid).cloned() {
                    if let Some(md5) = spr.md5.clone() {
                        let aspect = if spr.h > 0.0 { spr.w / spr.h } else { 1.0 };
                        let (dw, dh) = if aspect >= 1.0 {
                            (76.0, (76.0 / aspect).min(64.0))
                        } else {
                            ((64.0 * aspect).min(76.0), 64.0)
                        };
                        let _ = env.draw_project_asset(
                            painter,
                            view,
                            &self.project_id,
                            "characters",
                            &md5,
                            cur.x - dw * 0.5 - 4.0,
                            cur.y - dh * 0.5 - 6.0,
                            dw,
                            dh,
                            Color32::WHITE,
                        );
                    }
                }
            }
        }

        // Palette strip and papercut edge.
        blocks_ui::draw_palette_chrome(
            painter,
            view,
            env,
            self.category,
            pointer,
            &layout.cells,
            &self.project_id,
            &self.project,
            !self.undo_stack.is_empty(),
            !self.redo_stack.is_empty(),
            input.down,
        );
        self.draw_palette_help(painter, view);
        if let Some(ci) = self.palette_shake {
            if let Some(cell) = layout.cells.get(ci) {
                let _ = env.draw_builtin(
                    painter,
                    view,
                    "assets/ui/closeit.svg",
                    cell.x - 6.0,
                    cell.y - 6.0,
                    34.0,
                    33.0,
                    Color32::WHITE,
                );
            }
        }

        // Scripts.
        self.draw_scripts(painter, view, env);

        // Yellow folded page corner at the top right (decorative in this port).
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/ui/info.svg",
            1024.0 - 44.0,
            0.0,
            44.0,
            46.0,
            Color32::WHITE,
        );

        // Top-level overlays: dragged blocks and delete puffs render above
        // every editor panel and outside the scripts clip rectangle.
        self.draw_drag_overlay(painter, view, env);
        self.draw_puffs(painter, view);
        self.draw_num_edit(painter, view, input, env);
    }

    fn num_edit_field_rect(&self) -> Option<Rect> {
        let ne = self.num_edit.as_ref()?;
        let sid = self.selected_id()?;
        let spr = self.project.page().sprite(&sid)?;
        let block = find_block(spr.scripts.get(ne.script)?, &ne.path)?;
        let bx = block.dx - self.script_scroll_x;
        let by = SCRIPTS_Y + block.dy - self.script_scroll;
        Some(arg_field_rect(block, bx, by, 1.0))
    }

    /// Commit the active numeric edit (official `numEditDone`), recording
    /// undo and marking the project dirty only when the value changed.
    fn finish_num_edit(&mut self) {
        let Some(ne) = self.num_edit.take() else {
            return;
        };
        let raw = ne.buf.trim();
        let val = if raw.is_empty() || raw == "-" || raw == "-0" {
            0.0
        } else {
            raw.parse::<f64>().unwrap_or(0.0)
        };
        let val = if val.is_finite() { val } else { 0.0 };
        let val = if val == 0.0 { 0.0 } else { val };
        let new_arg = Arg::Num(val);
        let mut changed = false;
        if let Some(scripts) = self.mutable_scripts() {
            if let Some(script) = scripts.get_mut(ne.script) {
                if let Some(block) = find_block_mut(script, &ne.path) {
                    if block.arg != new_arg {
                        block.arg = new_arg;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            if let Some(history) = ne.history {
                self.commit_history(history);
            }
            self.mark_dirty();
        }
    }

    fn num_edit_press_key(&mut self, key: NumKey, env: &mut UiEnv) {
        if key == NumKey::Space {
            return;
        }
        env.play_ui_sound("keydown.wav");
        let Some(ne) = self.num_edit.as_mut() else {
            return;
        };
        if key == NumKey::Delete {
            let mut val = ne.buf.clone();
            val.pop();
            if val.is_empty() {
                val = "0".into();
            }
            ne.buf = val;
            return;
        }
        let c = match key {
            NumKey::Digit(c) => c.to_string(),
            NumKey::Minus => "-".to_string(),
            _ => return,
        };
        let old = if ne.edit_first {
            ne.edit_first = false;
            "0".to_string()
        } else {
            ne.buf.clone()
        };
        if c == "-" && old != "0" {
            env.play_ui_sound("boing.wav");
            return;
        }
        let candidate = if old == "0" {
            c
        } else {
            format!("{old}{c}")
        };
        if let Ok(n) = candidate.parse::<f64>() {
            if !n.is_finite() || n > 99.0 || n < -99.0 {
                env.play_ui_sound("boing.wav");
                return;
            }
        }
        ne.buf = candidate;
    }

    /// Handle keyboard and pointer input while the numeric keypad is open.
    /// Returns true when the event was consumed; a click outside commits the
    /// value and continues through normal editor hit-testing.
    fn handle_num_edit_input(&mut self, input: &FrameInput, env: &mut UiEnv) -> bool {
        let Some(field) = self.num_edit_field_rect() else {
            self.finish_num_edit();
            return false;
        };
        if input.modifiers.command {
            self.finish_num_edit();
            return false;
        }
        if input.key_pressed(Key::Escape) {
            self.finish_num_edit();
            return true;
        }
        if input.key_pressed(Key::Backspace) || input.key_pressed(Key::Delete) {
            self.num_edit_press_key(NumKey::Delete, env);
            return true;
        }
        let mut typed = false;
        for ch in input.text.chars() {
            if ch.is_ascii_digit() {
                self.num_edit_press_key(NumKey::Digit(ch), env);
                typed = true;
            } else if ch == '-' {
                self.num_edit_press_key(NumKey::Minus, env);
                typed = true;
            }
        }
        if typed {
            return true;
        }
        if input.pressed {
            let Some(p) = input.ptr else {
                self.finish_num_edit();
                return false;
            };
            let pad = num_keypad_rect();
            if gfx::hit(pad, p) {
                let minus_allowed = self
                    .num_edit
                    .as_ref()
                    .map(|ne| ne.minus_allowed)
                    .unwrap_or(false);
                for i in 0..12 {
                    if gfx::hit(num_key_rect(i), p) {
                        let key = num_key_for_index(i, minus_allowed);
                        self.num_edit_press_key(key, env);
                        break;
                    }
                }
                // Swallow the matching release so it cannot click a block
                // behind the floating keypad.
                self.ignore_release = true;
                return true;
            }
            if gfx::hit(field, p) {
                self.ignore_release = true;
                return true;
            }
            self.finish_num_edit();
            return false;
        }
        false
    }

    /// Draw the active blue numeric field plus the official floating keypad.
    fn draw_num_edit(
        &self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        let Some(ne) = &self.num_edit else {
            return;
        };
        if let Some(field) = self.num_edit_field_rect() {
            let clip = gfx::clip_painter(painter, view, scripts_rect());
            gfx::rounded_rect(
                &clip,
                view,
                field.min.x,
                field.min.y + 1.0,
                field.width(),
                field.height(),
                12.0,
                Color32::from_rgba_unmultiplied(40, 165, 218, 128),
                None,
            );
            gfx::rounded_rect(
                &clip,
                view,
                field.min.x,
                field.min.y,
                field.width(),
                field.height(),
                12.0,
                Color32::from_rgb(40, 165, 218),
                Some((2.0, Color32::from_rgb(157, 199, 213))),
            );
            gfx::text_family(
                &clip,
                view,
                field.center().x,
                field.center().y - 0.5,
                Align2::CENTER_CENTER,
                &ne.buf,
                14.0,
                Color32::WHITE,
                true,
                "verdana",
            );
        }

        let pad = num_keypad_rect();
        // CSS box-shadow: 2px 2px 0 #aaa; radius 6px; 1px #B9C0C6 border.
        gfx::rounded_rect(
            painter,
            view,
            pad.min.x + 2.0,
            pad.min.y + 2.0,
            pad.width(),
            pad.height(),
            6.0,
            Color32::from_rgb(170, 170, 170),
            None,
        );
        gfx::rounded_rect(
            painter,
            view,
            pad.min.x,
            pad.min.y,
            pad.width(),
            pad.height(),
            6.0,
            Color32::from_rgb(253, 253, 253),
            Some((1.0, Color32::from_rgb(185, 192, 198))),
        );
        let ptr = input.ptr;
        for i in 0..12 {
            let key = num_key_for_index(i, ne.minus_allowed);
            let r = num_key_rect(i);
            let pressed = input.down && ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
            match key {
                NumKey::Space => {}
                NumKey::Delete => {
                    let rel = if pressed {
                        "assets/ui/deletedown.svg"
                    } else {
                        "assets/ui/deleteup.svg"
                    };
                    let _ = env.draw_builtin(
                        painter,
                        view,
                        rel,
                        r.min.x,
                        r.min.y,
                        r.width(),
                        r.height(),
                        Color32::WHITE,
                    );
                }
                NumKey::Digit(_) | NumKey::Minus => {
                    let rel = if pressed {
                        "assets/ui/keydown.svg"
                    } else {
                        "assets/ui/keyup.svg"
                    };
                    let _ = env.draw_builtin(
                        painter,
                        view,
                        rel,
                        r.min.x,
                        r.min.y,
                        r.width(),
                        r.height(),
                        Color32::WHITE,
                    );
                    let (label, size, family) = match key {
                        NumKey::Digit(c) => (c.to_string(), 16.0, "roboto"),
                        NumKey::Minus => ("-".to_string(), 24.0, "verdana"),
                        _ => continue,
                    };
                    let cy = if matches!(key, NumKey::Minus) {
                        r.center().y - 1.0
                    } else {
                        r.center().y
                    };
                    // CSS text-shadow: 0 1px #fff over #999 bold label.
                    gfx::text_family(
                        painter,
                        view,
                        r.center().x,
                        cy + 1.0,
                        Align2::CENTER_CENTER,
                        &label,
                        size,
                        Color32::WHITE,
                        true,
                        family,
                    );
                    gfx::text_family(
                        painter,
                        view,
                        r.center().x,
                        cy,
                        Align2::CENTER_CENTER,
                        &label,
                        size,
                        Color32::from_rgb(153, 153, 153),
                        true,
                        family,
                    );
                }
            }
        }
    }

    fn spawn_puff(&mut self, pos: Pos2) {
        self.puffs.push(Puff {
            pos,
            started: Instant::now(),
        });
    }

    fn draw_puffs(&mut self, painter: &Painter, view: View) {
        let life = Duration::from_millis(340);
        self.puffs.retain(|p| p.started.elapsed() < life);
        for puff in &self.puffs {
            let t = (puff.started.elapsed().as_secs_f32() / 0.34).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(2);
            let fade = (1.0 - t).powf(1.15);
            let alpha = (245.0 * fade).round() as u8;
            let edge_alpha = (150.0 * fade).round() as u8;
            // A small cluster of overlapping cloud circles that expands and
            // dissipates like a cartoon poof.
            for (i, (ox, oy)) in [
                (0.0f32, 0.0f32),
                (1.0, 0.0),
                (-1.0, 0.0),
                (0.55, 0.8),
                (-0.55, 0.8),
                (0.45, -0.8),
                (-0.45, -0.8),
            ]
            .iter()
            .enumerate()
            {
                let spread = 3.0 + ease * 18.0 + if i == 0 { 0.0 } else { 2.0 };
                let rad = (5.0 + ease * 8.0) * if i == 0 { 1.15 } else { 0.9 };
                let cx = puff.pos.x + ox * spread;
                let cy = puff.pos.y + oy * spread;
                gfx::circle(
                    painter,
                    view,
                    cx,
                    cy,
                    rad,
                    Color32::from_rgba_unmultiplied(248, 249, 250, alpha),
                    Some((
                        1.2,
                        Color32::from_rgba_unmultiplied(128, 138, 148, edge_alpha),
                    )),
                );
            }
        }
    }

    /// Official Palette.openPaletteBalloon/drawBalloon: #4682B5 rounded
    /// bubble 36 px tall with 4 px corners, 11 px tail, white bold 14 px text.
    fn draw_palette_help(&self, painter: &Painter, view: View) {
        let Some((cell, text, _)) = &self.palette_help else {
            return;
        };
        let font = 14.0f32;
        let tw = painter
            .layout_no_wrap(
                text.clone(),
                egui::FontId::new(
                    (font * view.scale).max(1.0),
                    gfx::font_family_named("roboto", true),
                ),
                Color32::WHITE,
            )
            .size()
            .x
            / view.scale;
        let w = (16.0 + tw).max(36.0);
        let h = 36.0f32;
        let cx = cell.center().x;
        let y = cell.min.y - h;
        let x = cx - w / 2.0;
        // Rounded top corners, square bottom edge with an 11 px tail.
        let curve = 4.0f32;
        gfx::rounded_rect(
            painter,
            view,
            x,
            y,
            w,
            h - 11.0,
            curve,
            Color32::from_rgb(70, 130, 181),
            None,
        );
        painter.rect_filled(
            view.rect(x, y + h - 12.0, w, 3.0),
            0.0,
            Color32::from_rgb(70, 130, 181),
        );
        let tri = vec![
            view.pt(cx - 11.0, y + h - 11.0),
            view.pt(cx + 11.0, y + h - 11.0),
            view.pt(cx, y + h),
        ];
        painter.add(egui::Shape::convex_polygon(
            tri,
            Color32::from_rgb(70, 130, 181),
            egui::Stroke::NONE,
        ));
        gfx::text_family(
            painter,
            view,
            cx,
            y + 10.0,
            Align2::CENTER_CENTER,
            text,
            font,
            Color32::WHITE,
            true,
            "roboto",
        );
    }

    /// Draws the selected character as the original grey-outline workspace
    /// watermark: every opaque pixel becomes white, silhouette edges and strong
    /// inner contrast edges are stroked `#B3B3B3`, then fitted in 145 x 145.
    fn draw_workspace_watermark(&self, painter: &Painter, view: View, env: &mut UiEnv) {
        let Some(spr) = self.selected_sprite() else {
            return;
        };
        if spr.kind == SpriteType::Text {
            return;
        }
        let Some(md5) = &spr.md5 else {
            return;
        };
        let Some(path) = env
            .store
            .resolve_asset_path(&self.project_id, "characters", md5)
        else {
            return;
        };
        let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let is_svg = filename.to_ascii_lowercase().ends_with(".svg");
        let key = format!("watermark:{}", path.display());
        if env.tex.get_existing(&key).is_none() {
            let Ok(bytes) = std::fs::read(&path) else {
                return;
            };
            if is_svg {
                // Exact original SVGTools.getWatermark logic: white fills,
                // dark/Border fills and Draw strokes changed to #B3B3B3.
                if let Ok(src) = std::str::from_utf8(&bytes) {
                    let marked = watermark_svg(src, "#B3B3B3");
                    if let Ok(img) =
                        crate::assets::rasterize("watermark.svg", marked.as_bytes(), 1.5)
                    {
                        let _ = env.tex.get_raster(env.ctx, &key, img);
                    }
                }
            } else if let Ok(img) = crate::assets::rasterize(filename, &bytes, 1.5) {
                // Painted characters are raster PNGs, so derive a white-fill /
                // grey line-art approximation from their alpha and contrast.
                let wm = watermark_raster(img);
                let _ = env.tex.get_raster(env.ctx, &key, wm);
            }
        }
        let Some(tex) = env.tex.get_existing(&key) else {
            return;
        };
        let clip = gfx::clip_painter(painter, view, scripts_rect());
        let aspect = if tex.logical_h > 0.0 {
            tex.logical_w / tex.logical_h
        } else {
            1.0
        };
        let (dw, dh) = if aspect >= 1.0 {
            (145.0, 145.0 / aspect.max(0.05))
        } else {
            (145.0 * aspect, 145.0)
        };
        let x = 25.0 + (145.0 - dw) * 0.5;
        let y = SCRIPTS_Y + 20.0 + (145.0 - dh) * 0.5;
        gfx::image_v(&clip, view, tex, x, y, dw, dh, Color32::WHITE);
    }

    fn draw_left_panel(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        layout: &FrameLayout,
    ) {
        let lp = left_panel();
        let clip = gfx::clip_painter(
            painter,
            view,
            gfx::vrect(0.0, lp.min.y - 2.0, 270.0, 470.0 - (lp.min.y - 2.0)),
        );
        let pointer = input.ptr;
        let sprite_total = layout.sprite_cards.len();

        // Sprite cards are the original PNG selector frames drawn directly on
        // the wooden background (no enclosing beige panel, no background row).
        for (sid, card, paint_r, del_r) in &layout.sprite_cards {
            if card.max.y < lp.min.y - 2.0 || card.min.y > 470.0 {
                continue;
            }
            let Some(spr) = self.project.page().sprite(sid) else {
                continue;
            };
            let (ox, oy) = self.shake_offset(layout.sprite_cards.len());
            let card = gfx::vrect(
                card.min.x + ox,
                card.min.y + oy,
                card.width(),
                card.height(),
            );
            let paint_r = gfx::vrect(
                paint_r.min.x + ox,
                paint_r.min.y + oy,
                paint_r.width(),
                paint_r.height(),
            );
            let del_r = gfx::vrect(
                del_r.min.x + ox,
                del_r.min.y + oy,
                del_r.width(),
                del_r.height(),
            );
            let selected = self.selected.as_deref() == Some(sid.as_str());
            let frame_asset = if selected {
                "assets/ui/viewOn.png"
            } else {
                "assets/ui/viewOff.png"
            };
            let drew = env.draw_builtin(
                &clip,
                view,
                frame_asset,
                card.min.x,
                card.min.y,
                card.width(),
                card.height(),
                Color32::WHITE,
            );
            if !drew {
                gfx::rounded_rect(
                    &clip,
                    view,
                    card.min.x,
                    card.min.y,
                    card.width(),
                    card.height(),
                    10.0,
                    if selected {
                        Color32::from_rgb(255, 225, 160)
                    } else {
                        Color32::WHITE
                    },
                    Some((2.0, Color32::from_rgb(240, 150, 50))),
                );
            }

            // Character thumbnail (`.thumbcanvas` top/left 5, ~64 x 64).
            let tbox = gfx::vrect(card.min.x + 5.0, card.min.y + 5.0, 58.0, 58.0);
            if let Some(md5) = &spr.md5 {
                let aspect = if spr.h > 0.0 { spr.w / spr.h } else { 1.0 };
                let (dw, dh) = if aspect >= 1.0 {
                    (58.0, (58.0 / aspect).min(58.0))
                } else {
                    ((58.0 * aspect).min(58.0), 58.0)
                };
                if !env.draw_project_asset(
                    &clip,
                    view,
                    &self.project_id,
                    "characters",
                    md5,
                    tbox.center().x - dw / 2.0,
                    tbox.center().y - dh / 2.0,
                    dw,
                    dh,
                    Color32::WHITE,
                ) {
                    gfx::circle(
                        &clip,
                        view,
                        tbox.center().x,
                        tbox.center().y,
                        16.0,
                        Color32::from_rgb(226, 206, 190),
                        None,
                    );
                }
            }

            // Name label: selected -> orange on the white pill; unselected ->
            // grey directly on the white card (`.sname` metrics from CSS).
            let name = truncate_text(&spr.name, 14);
            if selected {
                gfx::text(
                    &clip,
                    view,
                    card.min.x + 117.0,
                    card.min.y + 40.0,
                    Align2::CENTER_CENTER,
                    &name,
                    13.0,
                    Color32::from_rgb(249, 167, 55),
                    true,
                );
            } else {
                gfx::text(
                    &clip,
                    view,
                    card.min.x + 122.0,
                    card.min.y + 38.0,
                    Align2::CENTER_CENTER,
                    &name,
                    13.0,
                    Color32::from_rgb(153, 153, 153),
                    true,
                );
            }

            // Paint-brush button (only on the selected card while editable).
            if selected && self.editable {
                let pressed = pointer.map(|p| gfx::hit(paint_r, p)).unwrap_or(false) && input.down;
                let brush = if pressed {
                    "assets/paint/paintbrushPressed.svg"
                } else {
                    "assets/paint/paintbrush.svg"
                };
                let _ = env.draw_builtin(
                    &clip,
                    view,
                    brush,
                    paint_r.min.x,
                    paint_r.min.y,
                    paint_r.width(),
                    paint_r.height(),
                    Color32::WHITE,
                );
            }

            // Delete X is shown on every card only while shuffle mode is
            // active, matching the original long-press shaking behaviour.
            if sprite_total > 1 && self.shake_mode {
                let _ = env.draw_builtin(
                    &clip,
                    view,
                    "assets/ui/closeit.svg",
                    del_r.min.x,
                    del_r.min.y,
                    del_r.width(),
                    del_r.height(),
                    Color32::WHITE,
                );
            }
            // `Thumbs.quickHighlight`: block drag hovering a compatible sibling
            // card, or the 300 ms flash after a successful copy drop.
            let sel_kind_ok = self
                .selected
                .as_deref()
                .and_then(|id| self.project.page().sprite(id))
                .map(|cur| cur.kind == spr.kind)
                .unwrap_or(false);
            let hover_copy = self
                .drag
                .as_ref()
                .map(|d| {
                    d.moved
                        && !d.from_palette
                        && !selected
                        && sel_kind_ok
                        && pointer.map(|p| gfx::hit(card, p)).unwrap_or(false)
                })
                .unwrap_or(false);
            let flashed = self
                .sprite_flash
                .as_ref()
                .map(|(id, at)| id == sid && at.elapsed() < Duration::from_millis(300))
                .unwrap_or(false);
            if hover_copy || flashed {
                gfx::rounded_rect(
                    &clip,
                    view,
                    card.min.x + 1.0,
                    card.min.y + 1.0,
                    card.width() - 2.0,
                    card.height() - 2.0,
                    9.0,
                    Color32::from_rgba_unmultiplied(255, 236, 150, 110),
                    Some((2.0, Color32::from_rgb(250, 190, 80))),
                );
            }
        }

        // Add-character card: original `newsprite2.png` (blue circle + only).
        let ar = layout.add_sprite;
        if ar.max.y >= lp.min.y - 2.0
            && ar.min.y <= 470.0
            && !env.draw_builtin(
                &clip,
                view,
                "assets/ui/newsprite2.png",
                ar.min.x,
                ar.min.y,
                ar.width(),
                ar.height(),
                Color32::WHITE,
            )
        {
            gfx::circle(
                &clip,
                view,
                ar.min.x + 26.0,
                ar.center().y,
                14.0,
                Color32::from_rgb(73, 143, 201),
                Some((2.0, Color32::WHITE)),
            );
        }
        // Thin grey scrollbar alongside the sprite list (`.scrollbar .sbthumb`).
        let cards_h = sprite_total as f32 * 76.0;
        if cards_h > 0.0 {
            let view_h = left_panel().height();
            let track_h = cards_h.min(view_h);
            let thumb_h = if cards_h > view_h {
                (view_h * view_h / cards_h).max(28.0)
            } else {
                track_h
            };
            let max_scroll = (cards_h - view_h).max(0.0);
            let thumb_y = if max_scroll > 0.0 {
                SPRITE_TOP + (self.sprite_scroll / max_scroll) * (view_h - thumb_h)
            } else {
                SPRITE_TOP
            };
            gfx::rounded_rect(
                painter,
                view,
                248.0,
                thumb_y,
                8.0,
                thumb_h,
                4.0,
                Color32::from_rgb(199, 199, 200),
                None,
            );
        }
    }

    fn draw_pages_panel(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        layout: &FrameLayout,
    ) {
        let rp = right_panel();
        let clip = gfx::clip_painter(
            painter,
            view,
            gfx::vrect(rp.min.x - 8.0, PAGE_TOP, rp.width() + 16.0, 440.0),
        );
        let _pointer = input.ptr;
        let current_idx = self.project.data.current_page_index();
        let n_pages = self.project.data.pages.len();
        if self.page_thumbs.len() != n_pages || self.page_thumb_hashes.len() != n_pages {
            self.page_thumbs.clear();
            self.page_thumb_hashes.clear();
        }
        // Official ScratchJr only regenerates page thumbnails when a run
        // stops or the page is edited, not on every animation frame.
        let refresh_thumbs = self.runtime.inactive();
        for i in 0..n_pages {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            format!("{:?}", self.project.data.pages[i]).hash(&mut h);
            let hash = h.finish();
            if refresh_thumbs
                && (self.page_thumb_hashes.get(i).copied() != Some(hash)
                    || self.page_thumbs.get(i).is_none())
            {
                let png = crate::thumbnail::render_page_thumbnail(
                    env.store,
                    &self.project_id,
                    &self.project,
                    i,
                )
                .ok()
                .and_then(|bytes| image::load_from_memory(&bytes).ok())
                .map(|img| img.to_rgba8());
                let tex = if let Some(rgba) = png {
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    env.ctx.load_texture(
                        format!("page_thumb_{i}_{hash}"),
                        color,
                        egui::TextureOptions::LINEAR,
                    )
                } else {
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [1, 1],
                        &[245, 242, 247, 255],
                    );
                    env.ctx.load_texture(
                        format!("page_thumb_blank_{i}_{hash}"),
                        color,
                        egui::TextureOptions::LINEAR,
                    )
                };
                if self.page_thumbs.len() <= i {
                    self.page_thumbs.resize_with(i + 1, || tex.clone());
                    self.page_thumb_hashes.resize(i, 0);
                    self.page_thumb_hashes.push(hash);
                } else {
                    self.page_thumbs[i] = tex;
                    self.page_thumb_hashes[i] = hash;
                }
            }
        }
        // Page cards use the original `pageOn.png` / `pageOff.png` frames and
        // the `numOn.svg` / `numOff.svg` corner badges, with no enclosing panel
        // and no "Pages" heading.
        for (i, card, del) in &layout.page_cards {
            if card.max.y < rp.min.y - 10.0 || card.min.y > PAGE_VIEW_BOTTOM + 10.0 {
                continue;
            }
            let (ox, oy) = self.shake_offset(*i);
            let card = gfx::vrect(
                card.min.x + ox,
                card.min.y + oy,
                card.width(),
                card.height(),
            );
            let del = gfx::vrect(del.min.x + ox, del.min.y + oy, del.width(), del.height());
            let selected = *i == current_idx;
            let frame_asset = if selected {
                "assets/ui/pageOn.png"
            } else {
                "assets/ui/pageOff.png"
            };
            if !env.draw_builtin(
                &clip,
                view,
                frame_asset,
                card.min.x,
                card.min.y,
                card.width(),
                card.height(),
                Color32::WHITE,
            ) {
                gfx::rounded_rect(
                    &clip,
                    view,
                    card.min.x,
                    card.min.y,
                    card.width(),
                    card.height(),
                    8.0,
                    if selected {
                        Color32::from_rgb(249, 167, 55)
                    } else {
                        Color32::WHITE
                    },
                    Some((2.0, Color32::from_rgb(210, 150, 70))),
                );
            }
            let drag_hover = self
                .sprite_drag
                .as_ref()
                .map(|(_, st, cur)| {
                    ((cur.x - st.x).powi(2) + (cur.y - st.y).powi(2)).sqrt() > 8.0
                        && !selected
                        && input.ptr.map(|p| gfx::hit(card, p)).unwrap_or(false)
                })
                .unwrap_or(false);
            let flashed = self
                .page_flash
                .as_ref()
                .map(|(pi, at)| *pi == *i && at.elapsed() < Duration::from_millis(300))
                .unwrap_or(false);
            if drag_hover || flashed {
                gfx::rounded_rect(
                    &clip,
                    view,
                    card.min.x + 1.0,
                    card.min.y + 1.0,
                    card.width() - 2.0,
                    card.height() - 2.0,
                    8.0,
                    Color32::from_rgba_unmultiplied(255, 236, 150, 110),
                    Some((2.0, Color32::from_rgb(250, 190, 80))),
                );
            }
            // Inner page preview: actual rendered snapshot of the page.
            let preview = gfx::vrect(card.min.x + 8.0, card.min.y + 7.0, 129.0, 96.75);
            let pclip = gfx::clip_painter(&clip, view, preview);
            if let Some(tex) = self.page_thumbs.get(*i) {
                pclip.image(
                    tex.id(),
                    view.vr(preview),
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                gfx::rect(
                    &pclip,
                    view,
                    preview.min.x,
                    preview.min.y,
                    preview.width(),
                    preview.height(),
                    Color32::from_rgb(245, 242, 247),
                    None,
                );
            }
            let page = &self.project.data.pages[*i];

            // Page-number badge at the top right (`numOn.svg` / `numOff.svg`).
            let badge = if selected {
                "assets/ui/numOn.svg"
            } else {
                "assets/ui/numOff.svg"
            };
            let bx = card.max.x - 25.0;
            let by = card.min.y - 6.0;
            if !env.draw_builtin(&clip, view, badge, bx, by, 24.0, 24.0, Color32::WHITE) {
                gfx::circle(
                    &clip,
                    view,
                    bx + 12.0,
                    by + 12.0,
                    10.0,
                    if selected {
                        Color32::from_rgb(242, 163, 72)
                    } else {
                        Color32::from_rgb(120, 140, 155)
                    },
                    Some((1.6, Color32::WHITE)),
                );
            }
            gfx::text(
                &clip,
                view,
                bx + 12.0,
                by + 11.5,
                Align2::CENTER_CENTER,
                &page.num.to_string(),
                11.5,
                Color32::WHITE,
                true,
            );

            // Delete X appears only in long-press shuffle mode; deleting the
            // last remaining page resets to a fresh blank page.
            if self.shake_mode {
                let _ = env.draw_builtin(
                    &clip,
                    view,
                    "assets/ui/closeit.svg",
                    del.min.x,
                    del.min.y,
                    del.width(),
                    del.height(),
                    Color32::WHITE,
                );
            }
        }

        // Drop indicator while dragging a page (pageTarget.png 145 x 109).
        if let Some((_from, start, cur)) = self.page_drag {
            let dist = ((cur.x - start.x).powi(2) + (cur.y - start.y).powi(2)).sqrt();
            if dist > 8.0 {
                let n = self.project.data.pages.len();
                let slot = ((cur.y - PAGE_TOP + self.page_scroll) / PAGE_STEP)
                    .floor()
                    .clamp(0.0, (n - 1) as f32) as usize;
                let ty = PAGE_TOP + slot as f32 * PAGE_STEP - self.page_scroll;
                let _ = env.draw_builtin(
                    &clip,
                    view,
                    "assets/ui/pageTarget.png",
                    PAGE_LEFT - 3.0,
                    ty - 3.0,
                    151.0,
                    115.0,
                    Color32::WHITE,
                );
            }
        }

        // Add-page card: original `newpage.png` (145 x 109, blue + only).
        if layout.show_page_add {
            let ar = layout.page_add;
            if ar.max.y >= rp.min.y - 10.0
                && ar.min.y <= PAGE_VIEW_BOTTOM + 10.0
                && !env.draw_builtin(
                    &clip,
                    view,
                    "assets/ui/newpage.png",
                    ar.min.x,
                    ar.min.y,
                    ar.width(),
                    ar.height(),
                    Color32::WHITE,
                )
            {
                gfx::circle(
                    &clip,
                    view,
                    ar.min.x + 40.0,
                    ar.center().y,
                    14.0,
                    Color32::from_rgb(73, 143, 201),
                    Some((2.0, Color32::WHITE)),
                );
            }
        }
    }

    fn max_script_scroll(&self) -> f32 {
        let scripts = self.scripts_clone();
        let mut bottom = 0.0f32;
        for script in &scripts {
            for b in script {
                let (_, h) = blocks_ui::repeat_extents(b);
                bottom = bottom.max(b.dy + h);
            }
        }
        (bottom + 44.0 - SCRIPTS_H).max(0.0)
    }

    fn max_script_scroll_x(&self) -> f32 {
        let scripts = self.scripts_clone();
        let mut right = 0.0f32;
        for script in &scripts {
            for b in script {
                right = right.max(b.dx + blocks_ui::block_total_width(b));
            }
        }
        (right + 64.0 - 1024.0).max(0.0)
    }

    fn scroll_pos(&self, p: Pos2) -> Pos2 {
        egui::pos2(
            p.x + self.script_scroll_x,
            p.y + self.script_scroll,
        )
    }

    fn script_arrows(&self) -> (Rect, Rect, Rect, Rect) {
        let mid_y = SCRIPTS_Y + SCRIPTS_H * 0.5 - 28.0;
        let mid_x = 512.0 - 14.0;
        (
            gfx::vrect(0.0, mid_y, 26.0, 56.0),
            gfx::vrect(1024.0 - 26.0, mid_y, 26.0, 56.0),
            gfx::vrect(mid_x, SCRIPTS_Y, 28.0, 24.0),
            gfx::vrect(mid_x, 768.0 - 24.0, 28.0, 24.0),
        )
    }

    fn draw_scripts(&mut self, painter: &Painter, view: View, env: &mut UiEnv) {
        let Some(sid) = self.selected_id() else {
            return;
        };
        let Some(spr) = self.project.page().sprite(&sid) else {
            return;
        };
        let scroll = self.script_scroll;
        let scroll_x = self.script_scroll_x;
        let mut scripts = spr.scripts.clone();
        // Live caret preview: official `Scripts.insertCaret` inserts a real
        // grey caret block into the script tree and reflows it on every mouse
        // move.  Following blocks displace, a repeat caret wraps/adopts the
        // anchored chain, and enclosing C-blocks grow around it while the
        // dragged orange stack stays under the pointer in the overlay.
        if let Some(drag) = &self.drag {
            if drag.moved && !drag.stack.is_empty() {
                if let Some(first) = drag.stack.first() {
                    if let Some(dock) =
                        nearest_dock(&scripts, &drag.stack, first.dx, first.dy, 54.0)
                    {
                        if let Some(preview) =
                            simulate_caret_preview(&scripts, &drag.stack, &dock)
                        {
                            scripts = preview;
                        }
                    }
                }
            }
        }
        if scroll.abs() > 0.01 || scroll_x.abs() > 0.01 {
            for script in &mut scripts {
                shift_stack(script, -scroll_x, -scroll);
            }
        }
        let active = self.runtime.active_paths(&sid);
        let clip = gfx::clip_painter(painter, view, scripts_rect());
        for (si, script) in scripts.iter().enumerate() {
            let mut prefix = Vec::new();
            draw_sequence(
                &clip,
                view,
                env,
                &self.project_id,
                script,
                si,
                &mut prefix,
                &active,
            );
        }

        // Edge scroll arrows (only when content overflows that direction).
        let (al, ar, au, ad) = self.script_arrows();
        let max_x = self.max_script_scroll_x();
        let max_y = self.max_script_scroll();
        let over_clip = gfx::clip_painter(painter, view, scripts_rect());
        if max_x > 0.0 && scroll_x > 0.5 {
            let _ = env.draw_builtin(&over_clip, view, "assets/ui/arrowleft.svg", al.min.x, al.min.y, al.width(), al.height(), Color32::from_white_alpha(180));
        }
        if max_x > 0.0 && scroll_x < max_x - 0.5 {
            let _ = env.draw_builtin(&over_clip, view, "assets/ui/arrowright.svg", ar.min.x, ar.min.y, ar.width(), ar.height(), Color32::from_white_alpha(180));
        }
        if max_y > 0.0 && scroll > 0.5 {
            let _ = env.draw_builtin(&over_clip, view, "assets/ui/arrowup.svg", au.min.x, au.min.y, au.width(), au.height(), Color32::from_white_alpha(180));
        }
        if max_y > 0.0 && scroll < max_y - 0.5 {
            let _ = env.draw_builtin(&over_clip, view, "assets/ui/arrowdown.svg", ad.min.x, ad.min.y, ad.width(), ad.height(), Color32::from_white_alpha(180));
        }
    }

    /// Draw the dragged block stack (and dock caret) in an unclipped top-level
    /// pass so blocks picked from the palette or dragged out of the workspace
    /// stay above the stage, palette, panels, and folded corner instead of
    /// disappearing behind them.
    fn draw_drag_overlay(&self, painter: &Painter, view: View, env: &mut UiEnv) {
        let Some(drag) = &self.drag else {
            return;
        };
        if drag.from_palette && !drag.moved {
            return;
        }
        let scroll = self.script_scroll;
        let scroll_x = self.script_scroll_x;
        let mut stack = drag.stack.clone();

        // The grey caret preview is rendered in-sequence by `draw_scripts`
        // (official flowCaret), so only the orange dragged stack is drawn in
        // this unclipped top-level pass.  It stays under the pointer and above
        // the stage, palette and panels.

        if scroll.abs() > 0.01 || scroll_x.abs() > 0.01 {
            shift_stack(&mut stack, -scroll_x, -scroll);
        }
        let mut prefix = Vec::new();
        draw_stack_preview(painter, view, env, &self.project_id, &stack, &mut prefix);
    }

    // -----------------------------------------------------------------
    // Input handling (base UI)
    // -----------------------------------------------------------------

    fn handle_base_input(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
        layout: &FrameLayout,
    ) -> AppAction {
        let _ = (painter, view);
        self.script_scroll = self.script_scroll.clamp(0.0, self.max_script_scroll());
        self.script_scroll_x = self.script_scroll_x.clamp(0.0, self.max_script_scroll_x());
        let ptr = input.ptr;
        if input.released && self.swallow_release {
            self.swallow_release = false;
            return AppAction::None;
        }
        if input.down {
            self.ignore_release = false;
        }
        if input.released && self.ignore_release {
            self.ignore_release = false;
            return AppAction::None;
        }
        if self.num_edit.is_some() && self.handle_num_edit_input(input, env) {
            return AppAction::None;
        }
        // Keyboard: Escape cancels drags/popups.
        if input.key_pressed(Key::Escape) {
            self.param_popup = None;
            self.drag = None;
            self.stage_press = None;
        }
        if input.modifiers.command && input.key_pressed(Key::Z) {
            let ok = if input.modifiers.shift {
                self.redo_scripts()
            } else {
                self.undo_scripts()
            };
            if ok {
                env.play_ui_sound("tap.wav");
            }
        }
        if input.modifiers.command && input.key_pressed(Key::Y) && self.redo_scripts() {
            env.play_ui_sound("tap.wav");
        }

        // Long-press on a character/page card enters the original "shuffle"
        // mode after half a second; cards wobble and reveal delete badges.
        if let Some(hold) = self.hold.clone() {
            if input.down {
                let moved = ptr
                    .map(|p| {
                        ((p.x - hold.start_ptr.x).powi(2) + (p.y - hold.start_ptr.y).powi(2)).sqrt()
                    })
                    .unwrap_or(0.0);
                if moved > 14.0 {
                    self.hold = None;
                } else if !self.shake_mode && hold.started.elapsed() >= Duration::from_millis(480) {
                    self.shake_mode = true;
                    self.page_drag = None;
                    env.play_ui_sound("tap.wav");
                    env.ctx.request_repaint();
                }
            }
        }
        if let Some((_, _, cur)) = &mut self.page_drag {
            if input.down {
                if let Some(p) = ptr {
                    *cur = p;
                }
            } else {
                self.page_drag = None;
            }
        }
        if let Some((_, _, cur)) = &mut self.sprite_drag {
            if input.down {
                if let Some(p) = ptr {
                    *cur = p;
                }
            }
        }
        // Palette recorded-sound long-press (500 ms) enters shake mode;
        // other palette blocks fall back to their help balloon.
        if let Some((ci, start, at)) = self.palette_hold.clone() {
            if !input.down || ptr.map(|p| p.distance(start) > 7.0).unwrap_or(true) {
                self.palette_hold = None;
            } else if at.elapsed() >= Duration::from_millis(500) {
                self.palette_hold = None;
                self.palette_shake = Some(ci);
                self.drag = None;
                self.pending_history = None;
                env.play_ui_sound("tap.wav");
            } else {
                // The scheduler wakes exactly at the 500 ms threshold.
            }
        }

        // Wheel scrolling over side panels.
        if let Some(p) = ptr {
            if input.scroll_y.abs() > 0.0 {
                if gfx::hit(left_panel(), p) {
                    let n = self
                        .project
                        .page()
                        .sprites
                        .iter()
                        .filter(|s| s.kind != SpriteType::Text)
                        .count();
                    let content_h = n as f32 * SPRITE_STEP + SPRITE_H;
                    let max = (content_h - left_panel().height()).max(0.0);
                    self.sprite_scroll =
                        (self.sprite_scroll - input.scroll_y * 0.35).clamp(0.0, max);
                } else if gfx::hit(right_panel(), p) {
                    let n = self.project.data.pages.len();
                    let max = max_page_scroll(n);
                    self.page_scroll = (self.page_scroll - input.scroll_y * 0.35).clamp(0.0, max);
                } else if p.y >= SCRIPTS_Y && p.x >= 0.0 && p.x <= 1024.0 {
                    if input.modifiers.shift {
                        let max_x = self.max_script_scroll_x();
                        self.script_scroll_x =
                            (self.script_scroll_x - input.scroll_y * 0.65).clamp(0.0, max_x);
                    } else {
                        let max = self.max_script_scroll();
                        self.script_scroll =
                            (self.script_scroll - input.scroll_y * 0.65).clamp(0.0, max);
                    }
                }
            }
        }

        // Empty-background pan drag.
        if let Some((start, sx, sy)) = self.script_pan {
            if input.down {
                if let Some(p) = ptr {
                    self.script_scroll_x = (sx - (p.x - start.x))
                        .clamp(0.0, self.max_script_scroll_x());
                    self.script_scroll =
                        (sy - (p.y - start.y)).clamp(0.0, self.max_script_scroll());
                }
            } else {
                self.script_pan = None;
            }
        }

        // Active block drag.
        if let Some(mut drag) = self.drag.take() {
            if input.down {
                if let Some(p) = ptr {
                    let dist = ((p.x - drag.start_ptr.x).powi(2)
                        + (p.y - drag.start_ptr.y).powi(2))
                    .sqrt();
                    // Official desktop drag threshold is 7 px for both
                    // palette and workspace blocks (`Events.delta`).
                    let threshold = 7.0;
                    if !drag.moved && dist > threshold {
                        drag.moved = true;
                        env.play_ui_sound("grab.wav");
                        if drag.from_palette {
                            // Official Palette.prepareForDrag stops running scripts.
                            self.runtime.stop_all(&mut self.project);
                        }
                    }
                    if drag.moved && !drag.stack.is_empty() {
                        let nx = p.x - drag.grab.0 + self.script_scroll_x;
                        let ny = p.y - SCRIPTS_Y - drag.grab.1 + self.script_scroll;
                        let ddx = nx - drag.stack[0].dx;
                        let ddy = ny - drag.stack[0].dy;
                        shift_stack(&mut drag.stack, ddx, ddy);
                    }
                }
                self.drag = Some(drag);
                return AppAction::None;
            }
            if input.released || !input.down {
                let over_scripts = ptr
                    .map(|p| p.y >= SCRIPTS_Y && p.x >= 0.0 && p.x <= 1024.0)
                    .unwrap_or(false);
                if !drag.moved {
                    if drag.from_palette {
                        // Official Palette.clickBlock -> showHelp: tapping a
                        // palette block shows its description balloon; it does
                        // not insert a block.
                        self.pending_history = None;
                        if let Some(blk) = drag.stack.first() {
                            if let Some(cell) = layout.cells.iter().find(|c| {
                                gfx::hit(
                                    gfx::vrect(c.x, blocks_ui::PALETTE_Y, c.w + 4.5, blocks_ui::PALETTE_H),
                                    drag.start_ptr,
                                )
                            }) {
                                let desc = self.block_description(blk.kind, &blk.arg, env);
                                if !desc.is_empty() {
                                    self.palette_help = Some((
                                        gfx::vrect(cell.x, cell.y, cell.w, cell.h),
                                        desc,
                                        Instant::now(),
                                    ));
                                }
                            }
                        }
                    } else if let Some((si, path)) = drag.origin {
                        // Restore an untouched block stack to its exact slot.
                        self.pending_history = None;
                        let stack = drag.stack;
                        let scripts = self.mutable_scripts();
                        if let Some(scripts) = scripts {
                            restore_stack(scripts, si, &path, &stack);
                        }
                    }
                    return AppAction::None;
                }
                // Drop onto another character card = copy this script to that
                // sprite and put the original stack back where it came from.
                if !drag.from_palette && !over_scripts {
                    let target = ptr.and_then(|p| {
                        layout
                            .sprite_cards
                            .iter()
                            .find(|(sid, card, _, _)| {
                                sid != &self.selected.clone().unwrap_or_default()
                                    && gfx::hit(*card, p)
                            })
                            .map(|(sid, _, _, _)| sid.clone())
                    });
                    if let (Some(tid), Some((si, path))) = (target, drag.origin.clone()) {
                        let src_kind = self
                            .selected_id()
                            .and_then(|sid| self.project.page().sprite(&sid).map(|s| s.kind.clone()));
                        let dst_kind = self
                            .project
                            .page()
                            .sprite(&tid)
                            .map(|s| s.kind.clone());
                        if src_kind.is_some() && src_kind == dst_kind {
                            let stack = drag.stack;
                            if let Some(scripts) = self.mutable_scripts() {
                                restore_stack(scripts, si, &path, &stack);
                            }
                            let mut copy = stack.clone();
                            let delta = self
                                .project
                                .page()
                                .sprite(&tid)
                                .map(|s| s.scripts.len() as f32 * 3.0)
                                .unwrap_or(0.0);
                            shift_stack(&mut copy, delta, delta);
                            if let Some(dst) = self.project.page_mut().sprite_mut(&tid) {
                                dst.scripts.push(copy);
                            }
                            if let Some(before) = self.pending_history.take() {
                                self.commit_history(before);
                            }
                            self.mark_dirty();
                            self.sprite_flash = Some((tid.clone(), Instant::now()));
                            env.play_ui_sound("copy.wav");
                            return AppAction::None;
                        }
                    }
                }
                if !over_scripts {
                    if drag.from_palette {
                        self.pending_history = None;
                        return AppAction::None;
                    }
                    // Dropped outside the scripts workspace: remove with a puff.
                    self.drop_empty_scripts();
                    if let Some(before) = self.pending_history.take() {
                        self.commit_history(before);
                    }
                    self.mark_dirty();
                    self.spawn_puff(ptr.unwrap_or(drag.start_ptr));
                    env.play_ui_sound("cut.wav");
                    return AppAction::None;
                }
                let scripts = self.scripts_clone();
                let dock = drag
                    .stack
                    .first()
                    .map(|first| nearest_dock(&scripts, &drag.stack, first.dx, first.dy, 54.0))
                    .unwrap_or(None);
                let (fx, fy) = drag
                    .stack
                    .first()
                    .map(|b| (b.dx, b.dy))
                    .unwrap_or((100.0, 30.0));
                let mut dropped = false;
                if let Some(scripts) = self.mutable_scripts() {
                    let _ = apply_drop(scripts, drag.stack, fx, fy, dock.clone());
                    scripts.retain(|s| !s.is_empty());
                    dropped = true;
                }
                if dropped {
                    if let Some(before) = self.pending_history.take() {
                        self.commit_history(before);
                    }
                    self.mark_dirty();
                }
                env.play_ui_sound(if dock.is_some() {
                    "snap.wav"
                } else {
                    "tap.wav"
                });
            }
            return AppAction::None;
        }

        // Stage sprite press / drag / click.
        if let Some(mut st) = self.stage_press.take() {
            if input.down {
                if let Some(p) = ptr {
                        if self.editable
                        && !self.shake_mode
                        && !st.moved
                        && !st.resize_text
                        && st.press_at.elapsed() >= Duration::from_millis(500)
                    {
                        self.shake_mode = true;
                        self.stage_shake = Some(st.sprite_id.clone());
                        st.moved = true;
                        env.play_ui_sound("tap.wav");
                        return AppAction::None;
                    }
                    let dist =
                        ((p.x - st.start_ptr.x).powi(2) + (p.y - st.start_ptr.y).powi(2)).sqrt();
                    let threshold = if self.fullscreen { 15.0 } else { 5.0 };
                    if !st.moved && dist > threshold && !st.resize_text {
                        st.moved = true;
                        env.play_ui_sound("grab.wav");
                        // Official Stage.startSpriteDrag detaches the sprite's
                        // running threads until drop.
                        self.paused_threads =
                            self.runtime.take_sprite_threads(&st.sprite_id);
                    }
                    if st.moved {
                        let dx = p.x - st.start_ptr.x;
                        let dy = p.y - st.start_ptr.y;
                        if st.resize_text {
                            let sw = st.start_text_size.0.max(20.0);
                            let sh = st.start_text_size.1.max(20.0);
                            let factor = (((sw + dx) / sw) + ((sh + dy) / sh)) * 0.5;
                            let factor = factor.clamp(0.2, 5.0);
                            let new_size = (st.start_fontsize * factor).clamp(8.0, 200.0);
                            if let Some(spr) = self.project.page_mut().sprite_mut(&st.sprite_id) {
                                if let Some(t) = &mut spr.text {
                                    t.fontsize = new_size;
                                    spr.h = (new_size * 1.35).max(12.0);
                                }
                            }
                        } else if let Some(spr) = self.project.page_mut().sprite_mut(&st.sprite_id)
                        {
                            let (nx, ny) =
                                stage::clamp_drag_position(spr, st.start_x + dx, st.start_y + dy);
                            spr.x = nx;
                            spr.y = ny;
                        }
                    }
                }
                self.stage_press = Some(st);
                return AppAction::None;
            }
            if input.released || !input.down {
                if st.moved {
                    if st.resize_text {
                        if let Some(before) = self.pending_history.take() {
                            self.commit_history(before);
                        }
                    } else if let Some(spr) = self.project.page_mut().sprite_mut(&st.sprite_id) {
                        spr.home_x = spr.x;
                        spr.home_y = spr.y;
                        spr.home_flip = spr.flip;
                    }
                    self.runtime.ensure_touch_monitors(&mut self.project);
                    self.mark_dirty();
                    env.play_ui_sound("tap.wav");
                } else if !st.resize_text {
                    self.on_sprite_click(st.sprite_id, env);
                }
                if !self.paused_threads.is_empty() {
                    let threads = std::mem::take(&mut self.paused_threads);
                    self.runtime.restore_threads(threads);
                    self.runtime.ensure_touch_monitors(&mut self.project);
                }
            }
            return AppAction::None;
        }

        if input.pressed {
            if let Some(p) = ptr {
                // Stage.
                if gfx::hit(stage_rect(), p) {
                    if let Some(idx) = stage::hit_sprite(
                        &self.project,
                        &self.project_id,
                        env.store,
                        stage_rect(),
                        p,
                    ) {
                        let spr = &self.project.page().sprites[idx];
                        let sid = spr.id.clone();
                        let sx = spr.x;
                        let sy = spr.y;
                        let fs = spr.text.as_ref().map(|t| t.fontsize).unwrap_or(36.0);
                        let text_size = stage::text_sprite_size(spr);
                        self.select_sprite(Some(sid.clone()));
                        self.mark_dirty();
                        self.stage_press = Some(StagePress {
                            sprite_id: sid,
                            start_ptr: p,
                            start_x: sx,
                            start_y: sy,
                            start_fontsize: fs,
                            start_text_size: text_size,
                            resize_text: false,
                            moved: false,
                            press_at: Instant::now(),
                        });
                    } else {
                        self.select_sprite(None);
                    }
                    return AppAction::None;
                }
                // Palette cells.
                for cell in &layout.cells {
                    let hit = gfx::vrect(
                        cell.x,
                        blocks_ui::PALETTE_Y,
                        cell.w + 4.5,
                        blocks_ui::PALETTE_H,
                    );
                    if gfx::hit(hit, p) {
                        match &cell.item {
                            PaletteItem::Block { kind, arg } => {
                                if *kind == BlockKind::PlayUserSnd && self.editable {
                                    if let Some(idx) = layout.cells.iter().position(|c| {
                                        std::ptr::eq(c, cell)
                                    }) {
                                        self.palette_hold = Some((idx, p, Instant::now()));
                                    }
                                }
                                self.pending_history = self.capture_history();
                                let mut block = Block::with_arg(*kind, arg.clone());
                                let grab = (cell.w * 0.5, cell.h * 0.45);
                                block.dx = p.x - grab.0 + self.script_scroll_x;
                                block.dy = p.y - SCRIPTS_Y - grab.1 + self.script_scroll;
                                self.drag = Some(DragState {
                                    stack: vec![block],
                                    grab,
                                    start_ptr: p,
                                    moved: false,
                                    from_palette: true,
                                    origin: None,
                                });
                                env.play_ui_sound("grab.wav");
                            }
                            PaletteItem::Record => {
                                if self.editable {
                                    self.start_recording(env);
                                }
                            }
                            PaletteItem::Spacer => {}
                        }
                        return AppAction::None;
                    }
                }
                // Workspace blocks.
                if self.editable && p.y >= SCRIPTS_Y && p.x >= 0.0 && p.x <= 1024.0 {
                    let scripts = self.scripts_clone();
                    if let Some((si, path)) = hit_workspace_block(&scripts, self.scroll_pos(p)) {
                        if let Some(block) = find_block(&scripts[si], &path).cloned() {
                            let bx = block.dx - self.script_scroll_x;
                            let by = SCRIPTS_Y + block.dy - self.script_scroll;
                            let field = arg_field_rect(&block, bx, by, 1.0);
                            if field.contains(p) && self.open_param(&block, si, &path, field, env) {
                                return AppAction::None;
                            }
                            // Official ScriptsPane.pickBlock stops running strips
                            // as soon as a workspace block is picked up.
                            if !self.runtime.inactive() {
                                self.runtime.stop_all(&mut self.project);
                            }
                            // Detach and start dragging.
                            self.pending_history = self.capture_history();
                            if let Some(scripts) = self.mutable_scripts() {
                                if let Some(script) = scripts.get_mut(si) {
                                    if let Some(stack) = detach_stack(script, &path) {
                                        self.drag = Some(DragState {
                                            stack,
                                            grab: (p.x - bx, p.y - by),
                                            start_ptr: p,
                                            moved: false,
                                            from_palette: false,
                                            origin: Some((si, path)),
                                        });
                                        env.play_ui_sound("grab.wav");
                                    }
                                }
                            }
                        }
                        return AppAction::None;
                    }
                    // Dragging empty workspace background pans the canvas.
                    if p.x > 26.0 && p.x < 998.0 {
                        self.script_pan =
                            Some((p, self.script_scroll_x, self.script_scroll));
                    }
                }
                // Long-press target on a side-panel card.
                if self.editable && !self.shake_mode {
                    for (sid, card, paint_r, del_r) in &layout.sprite_cards {
                        if gfx::hit(*card, p) && !gfx::hit(*paint_r, p) && !gfx::hit(*del_r, p) {
                            let selected = self.selected.as_deref() == Some(sid.as_str());
                            let paint_zone = selected
                                && gfx::hit(
                                    gfx::vrect(card.min.x + 72.0, card.min.y, card.width() - 72.0, card.height()),
                                    p,
                                );
                            if !paint_zone {
                                self.sprite_drag = Some((sid.clone(), p, p));
                            }
                            self.hold = Some(HoldState {
                                start_ptr: p,
                                started: Instant::now(),
                            });
                            return AppAction::None;
                        }
                    }
                    for (i, card, _) in &layout.page_cards {
                        if gfx::hit(*card, p) {
                            self.hold = Some(HoldState {
                                start_ptr: p,
                                started: Instant::now(),
                            });
                            if self.editable {
                                self.page_drag = Some((*i, p, p));
                            }
                            return AppAction::None;
                        }
                    }
                }
            }
        }

        if input.released {
            if let Some(ci) = self.palette_shake.take() {
                if let Some(p) = ptr {
                    if let Some(cell) = layout.cells.get(ci) {
                        let badge = gfx::vrect(cell.x - 6.0, cell.y - 6.0, 34.0, 33.0);
                        if gfx::hit(badge, p) {
                            if let PaletteItem::Block {
                                kind: BlockKind::PlayUserSnd,
                                arg,
                            } = &cell.item
                            {
                                let idx = match arg {
                                    Arg::Num(n) => *n as usize,
                                    Arg::Str(s) => s.parse::<usize>().unwrap_or(0),
                                    _ => 0,
                                };
                                self.delete_recorded_sound(idx, env);
                            }
                        }
                    }
                }
                return AppAction::None;
            }
            if let Some(p) = ptr {
                let (al, ar, au, ad) = self.script_arrows();
                let max_x = self.max_script_scroll_x();
                let max_y = self.max_script_scroll();
                let step = 120.0f32;
                if max_x > 0.0 && gfx::hit(al, p) && self.script_scroll_x > 0.5 {
                    self.script_scroll_x = (self.script_scroll_x - step).max(0.0);
                    return AppAction::None;
                }
                if max_x > 0.0 && gfx::hit(ar, p) && self.script_scroll_x < max_x - 0.5 {
                    self.script_scroll_x = (self.script_scroll_x + step).min(max_x);
                    return AppAction::None;
                }
                if max_y > 0.0 && gfx::hit(au, p) && self.script_scroll > 0.5 {
                    self.script_scroll = (self.script_scroll - step).max(0.0);
                    return AppAction::None;
                }
                if max_y > 0.0 && gfx::hit(ad, p) && self.script_scroll < max_y - 0.5 {
                    self.script_scroll = (self.script_scroll + step).min(max_y);
                    return AppAction::None;
                }
            }
            // Sprite card drag: dropping on a page thumbnail copies the sprite
            // to that page (official `Stage.copySprite`).
            if let Some((sid, start, cur)) = self.sprite_drag.take() {
                let dist = ((cur.x - start.x).powi(2) + (cur.y - start.y).powi(2)).sqrt();
                if dist > 8.0 {
                    self.hold = None;
                    let target = layout
                        .page_cards
                        .iter()
                        .find(|(i, card, _)| {
                            *i != self.project.data.current_page_index() && gfx::hit(*card, cur)
                        })
                        .map(|(i, _, _)| *i);
                    if let Some(ti) = target {
                        let src = self.project.page().sprite(&sid).cloned();
                        if let Some(mut spr) = src {
                            let base = spr
                                .name
                                .trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ')
                                .trim()
                                .to_string();
                            let base = if base.is_empty() { "Character".to_string() } else { base };
                            let new_id = self.project.data.pages[ti].unique_sprite_id(&base);
                            spr.id = new_id.clone();
                            let before = self.capture_history();
                            if let Some(page) = self.project.data.pages.get_mut(ti) {
                                if page.last_sprite.is_none() {
                                    page.last_sprite = Some(new_id.clone());
                                }
                                page.sprites.push(spr);
                            }
                            if let Some(before) = before {
                                self.commit_history(before);
                            }
                            self.mark_dirty();
                            self.page_flash = Some((ti, Instant::now()));
                            env.play_ui_sound("copy.wav");
                        }
                    }
                    return AppAction::None;
                }
            }
            if let Some((from, start, cur)) = self.page_drag.take() {
                let dist = ((cur.x - start.x).powi(2) + (cur.y - start.y).powi(2)).sqrt();
                if dist > 8.0 {
                    // Determine insertion target from pointer y over the page slots.
                    let n = self.project.data.pages.len();
                    let slot = ((cur.y - PAGE_TOP + self.page_scroll) / PAGE_STEP)
                        .floor()
                        .clamp(0.0, (n - 1) as f32) as usize;
                    if slot != from {
                        let before = self.capture_history();
                        self.runtime.stop_all(&mut self.project);
                        if self.project.move_page(from, slot) {
                            self.project.renumber_pages();
                            if let Some(before) = before {
                                self.commit_history(before);
                            }
                            self.mark_dirty();
                            env.play_ui_sound("snap.wav");
                        }
                    }
                    return AppAction::None;
                }
                // No drag: behave as a normal page click below.
                let current_idx = self.project.data.current_page_index();
                if from != current_idx {
                    self.runtime.stop_all(&mut self.project);
                    self.project.data.switch_page(from);
                    self.selected = None;
                    self.ensure_selected();
                    self.param_popup = None;
                    self.mark_dirty();
                    env.play_ui_sound("tap.wav");
                }
                return AppAction::None;
            }
            if let Some(hold) = self.hold.take() {
                if self.shake_mode {
                    // Release that activated shuffle mode: stay in it.
                    let _ = hold;
                    return AppAction::None;
                }
            }
            if self.shake_mode {
                if let Some(p) = ptr {
                    if let Some(sid) = self.stage_shake.clone() {
                        if let Some(spr) = self.project.page().sprite(&sid) {
                            let st_r = stage_rect();
                            let cx = st_r.min.x + spr.x;
                            let cy = st_r.min.y + spr.y;
                            let left = (cx - spr.w * spr.scale * 0.5).max(st_r.min.x);
                            let top = (cy - spr.h * spr.scale * 0.5).max(st_r.min.y);
                            let badge = gfx::vrect(left, top, 45.0, 44.0);
                            if gfx::hit(badge, p) {
                                self.delete_sprite_id(&sid);
                                self.shake_mode = false;
                                self.stage_shake = None;
                                env.play_ui_sound("cut.wav");
                                return AppAction::None;
                            }
                        }
                    }
                    let sprite_total = layout.sprite_cards.len();
                    if sprite_total > 1 {
                        for (sid, _, _, del_r) in &layout.sprite_cards {
                            if gfx::hit(*del_r, p) {
                                self.delete_sprite_id(sid);
                                env.play_ui_sound("cut.wav");
                                return AppAction::None;
                            }
                        }
                    }
                    for (i, _, del) in &layout.page_cards {
                        if gfx::hit(*del, p) {
                            self.delete_page_idx(*i);
                            env.play_ui_sound("cut.wav");
                            return AppAction::None;
                        }
                    }
                    self.shake_mode = false;
                    self.stage_shake = None;
                    env.play_ui_sound("tap.wav");
                    return AppAction::None;
                }
            }
            if let Some(p) = ptr {
                // Palette undo / redo buttons on the right of the strip.
                let undo_rect = gfx::vrect(
                    blocks_ui::PALETTE_X + 562.0,
                    blocks_ui::PALETTE_Y + 7.0,
                    50.0,
                    50.0,
                );
                let redo_rect = gfx::vrect(
                    blocks_ui::PALETTE_X + 612.0,
                    blocks_ui::PALETTE_Y + 7.0,
                    50.0,
                    50.0,
                );
                if self.editable && gfx::hit(undo_rect, p) {
                    if self.undo_scripts() {
                        env.play_ui_sound("tap.wav");
                    }
                    return AppAction::None;
                }
                if self.editable && gfx::hit(redo_rect, p) {
                    if self.redo_scripts() {
                        env.play_ui_sound("tap.wav");
                    }
                    return AppAction::None;
                }
                // Logo -> project chooser.
                if gfx::hit(logo_rect(), p) {
                    env.play_ui_sound("exittap.wav");
                    return AppAction::BackToLobby;
                }
                // Toolbar.
                if gfx::hit(grid_rect(), p) {
                    self.show_grid = !self.show_grid;
                    env.play_ui_sound("tap.wav");
                    return AppAction::None;
                }
                if gfx::hit(full_rect(), p) {
                    self.fullscreen = !self.fullscreen;
                    env.ctx
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                    env.play_ui_sound("tap.wav");
                    return AppAction::None;
                }
                if self.editable && gfx::hit(bg_rect(), p) {
                    self.runtime.stop_all(&mut self.project);
                    let modal = LibraryModal::new(LibraryKind::Background)
                        .with_project(&self.project_id, &self.project);
                    self.library = Some(modal);
                    env.play_ui_sound("entertap.wav");
                    return AppAction::None;
                }
                if self.editable && gfx::hit(text_rect(), p) {
                    self.add_text_sprite(env);
                    return AppAction::None;
                }
                if gfx::hit(reset_rect(), p) {
                    self.runtime.reset_all(&mut self.project);
                    self.accumulator = 0.0;
                    env.play_ui_sound("tap.wav");
                    return AppAction::None;
                }
                if gfx::hit(go_rect(), p) {
                    if self.runtime.inactive() {
                        self.runtime.run_green_flag(&mut self.project);
                        self.accumulator = 0.0;
                        env.play_ui_sound("keydown.wav");
                    } else {
                        self.runtime.stop_all(&mut self.project);
                        self.accumulator = 0.0;
                        env.play_ui_sound("keyup.wav");
                    }
                    return AppAction::None;
                }

                // Left panel: sprite cards and add card.
                let sprite_total = layout.sprite_cards.len();
                for (sid, card, paint_r, _del_r) in &layout.sprite_cards {
                    let selected = self.selected.as_deref() == Some(sid.as_str());
                    let card_hover = gfx::hit(*card, p);
                    let _ = sprite_total;
                    if selected
                        && self.editable
                        && (gfx::hit(*paint_r, p)
                            || gfx::hit(gfx::vrect(card.min.x + 72.0, card.min.y, card.width() - 72.0, card.height()), p))
                    {
                        self.open_paint_character(sid.clone(), env);
                        return AppAction::None;
                    }
                    if card_hover {
                        self.select_sprite(Some(sid.clone()));
                        env.play_ui_sound("tap.wav");
                        return AppAction::None;
                    }
                }
                if gfx::hit(layout.add_sprite, p) {
                    self.runtime.stop_all(&mut self.project);
                    let modal = LibraryModal::new(LibraryKind::Character)
                        .with_project(&self.project_id, &self.project);
                    self.library = Some(modal);
                    env.play_ui_sound("entertap.wav");
                    return AppAction::None;
                }

                // Right panel pages.
                let current_idx = self.project.data.current_page_index();
                let n_pages = self.project.data.pages.len();
                for (i, card, _del) in &layout.page_cards {
                    let card_hover = gfx::hit(*card, p);
                    let _ = n_pages;
                    if card_hover {
                        if *i != current_idx {
                            self.runtime.stop_all(&mut self.project);
                            self.project.data.switch_page(*i);
                            self.selected = None;
                            self.ensure_selected();
                            self.param_popup = None;
                            self.category = if self.category == 5 { 5 } else { self.category };
                            self.mark_dirty();
                            env.play_ui_sound("tap.wav");
                        }
                        return AppAction::None;
                    }
                }
                if self.editable && layout.show_page_add && gfx::hit(layout.page_add, p) {
                    let before = self.capture_history();
                    self.runtime.stop_all(&mut self.project);
                    let idx = self.project.add_page_after_current();
                    self.project.renumber_pages();
                    let n = self.project.data.pages.len();
                    let card_bottom = PAGE_TOP + (n - 1) as f32 * PAGE_STEP + PAGE_H;
                    let needed = (card_bottom + 4.0 - PAGE_VIEW_BOTTOM).max(0.0);
                    self.page_scroll = self.page_scroll.max(needed).clamp(0.0, max_page_scroll(n));
                    self.selected = None;
                    self.ensure_selected();
                    self._idx_unused(idx);
                    if let Some(before) = before {
                        self.commit_history(before);
                    }
                    self.mark_dirty();
                    env.play_ui_sound("entertap.wav");
                    return AppAction::None;
                }

                // Category tabs.
                for i in 0..6 {
                    if gfx::hit(palette_category_rect(i), p) {
                        self.category = i;
                        env.play_ui_sound("tap.wav");
                        return AppAction::None;
                    }
                }
            }
        }
        AppAction::None
    }

    fn _idx_unused(&self, _i: usize) {}

    fn scripts_clone(&self) -> Vec<Script> {
        self.selected_sprite()
            .map(|s| s.scripts.clone())
            .unwrap_or_default()
    }

    fn mutable_scripts(&mut self) -> Option<&mut Vec<Script>> {
        let sid = self.selected_id()?;
        self.project
            .page_mut()
            .sprite_mut(&sid)
            .map(|s| &mut s.scripts)
    }

    fn drop_empty_scripts(&mut self) {
        if let Some(scripts) = self.mutable_scripts() {
            scripts.retain(|s| !s.is_empty());
        }
    }

    fn on_sprite_click(&mut self, sid: String, env: &mut UiEnv) {
        // Text sprites open the inline text box on a single tap in the
        // original (`Stage.clickOnElement` -> `Sprite.clickOnText`).
        if self
            .project
            .page()
            .sprite(&sid)
            .map(|s| s.kind == SpriteType::Text)
            .unwrap_or(false)
        {
            if let Some(ed) = self.text_editor.as_mut() {
                if ed.sprite_id == sid {
                    return;
                }
            }
            self.open_editor_for_sprite(sid, env);
            return;
        }
        let now = Instant::now();
        let double = self
            .last_click
            .as_ref()
            .map(|(t, id)| *id == sid && now.duration_since(*t) < Duration::from_millis(430))
            .unwrap_or(false);
        if double {
            self.last_click = None;
            self.open_editor_for_sprite(sid, env);
            return;
        }
        self.last_click = Some((now, sid.clone()));
        self.select_sprite(Some(sid.clone()));
        self.mark_dirty();
        self.runtime.sprite_clicked(&mut self.project, &sid);
        env.play_ui_sound("tap.wav");
    }

    fn open_editor_for_sprite(&mut self, sid: String, env: &mut UiEnv) {
        let Some(spr) = self.project.page().sprite(&sid).cloned() else {
            return;
        };
        self.runtime.stop_all(&mut self.project);
        if spr.kind == SpriteType::Text {
            let Some(t) = spr.text.clone() else { return };
            if let Some(old) = &self.text_editor {
                if old.sprite_id == sid {
                    return;
                }
            }
            self.select_sprite(Some(sid.clone()));
            self.text_editor = Some(TextEditorState {
                sprite_id: sid,
                buf: t.text.clone(),
                color: t.color.clone(),
                fontsize: t.fontsize,
                original_text: t.text,
                original_color: t.color,
                original_fontsize: t.fontsize,
                original_y: spr.y,
                original_text_start: self.project.page().text_start_at,
                is_new: false,
                menu: TextMenu::None,
                history: self.capture_history(),
                focus_ready: false,
            });
        } else {
            self.paint = Some(PaintSession::new_character(
                env.store,
                &self.project_id,
                Some(&spr),
            ));
        }
        env.play_ui_sound("tap.wav");
    }

    fn open_paint_character(&mut self, sid: String, env: &mut UiEnv) {
        let Some(spr) = self.project.page().sprite(&sid).cloned() else {
            return;
        };
        if spr.kind == SpriteType::Text {
            self.open_editor_for_sprite(sid, env);
            return;
        }
        self.runtime.stop_all(&mut self.project);
        self.paint = Some(PaintSession::new_character(
            env.store,
            &self.project_id,
            Some(&spr),
        ));
        env.play_ui_sound("tap.wav");
    }

    fn open_paint_background_from(&mut self, env: &mut UiEnv, md5: Option<&str>) {
        self.runtime.stop_all(&mut self.project);
        self.paint = Some(PaintSession::new_background(
            env.store,
            &self.project_id,
            md5,
        ));
        env.play_ui_sound("tap.wav");
    }

    fn add_text_sprite(&mut self, env: &mut UiEnv) {
        let before = self.capture_history();
        self.runtime.stop_all(&mut self.project);
        let (id, y_start, before_start, color) = {
            let page = self.project.page_mut();
            let id = page.add_text();
            let y_start = page.text_start_at;
            let before_start = y_start;
            let fontsize = 36.0f32;
            let delta = fontsize * 1.35;
            page.text_start_at += delta;
            if page.text_start_at + delta > 360.0 {
                page.text_start_at = 42.0;
            }
            let color = page
                .sprite(&id)
                .and_then(|s| s.text.as_ref())
                .map(|t| t.color.clone())
                .unwrap_or_else(|| "#1b2a34".into());
            (id, y_start, before_start, color)
        };
        self.select_sprite(Some(id.clone()));
        self.text_editor = Some(TextEditorState {
            sprite_id: id,
            buf: String::new(),
            color: color.clone(),
            fontsize: 36.0,
            original_text: String::new(),
            original_color: color,
            original_fontsize: 36.0,
            original_y: y_start,
            original_text_start: before_start,
            is_new: true,
            menu: TextMenu::None,
            history: before,
            focus_ready: true,
        });
        env.play_ui_sound("entertap.wav");
    }

    fn open_param(
        &mut self,
        block: &Block,
        script: usize,
        path: &[usize],
        field: Rect,
        env: &mut UiEnv,
    ) -> bool {
        let kind = block.kind;
        match kind.arg_type() {
            ArgType::None | ArgType::SoundName => false,
            ArgType::Number => {
                // Official numberClicked: inline edit + floating keypad, not a
                // modal dialog. Commit any previous number first.
                self.finish_num_edit();
                self.num_edit = Some(NumEdit {
                    script,
                    path: path.to_vec(),
                    buf: block.arg.as_string(),
                    edit_first: true,
                    minus_allowed: kind
                        .bounds()
                        .map(|(lo, _)| lo < 0.0)
                        .unwrap_or(false),
                    history: self.capture_history(),
                });
                true
            }
            ArgType::Text => {
                self.value_modal = Some(ValueModal {
                    script,
                    path: path.to_vec(),
                    is_text: true,
                    title: "Edit Text".into(),
                    hint: "Type what the character should say:".into(),
                    buf: block.arg.as_string(),
                });
                env.play_ui_sound("keydown.wav");
                true
            }
            ArgType::MessageMenu => {
                self.param_popup = Some(ParamPopup {
                    script,
                    path: path.to_vec(),
                    kind: PopupKind::Message,
                    anchor: field,
                });
                env.play_ui_sound("tap.wav");
                true
            }
            ArgType::SpeedMenu => {
                self.param_popup = Some(ParamPopup {
                    script,
                    path: path.to_vec(),
                    kind: PopupKind::Speed,
                    anchor: field,
                });
                env.play_ui_sound("tap.wav");
                true
            }
            ArgType::RecordedSound => {
                self.param_popup = Some(ParamPopup {
                    script,
                    path: path.to_vec(),
                    kind: PopupKind::UserSound,
                    anchor: field,
                });
                env.play_ui_sound("tap.wav");
                true
            }
            ArgType::Page => {
                self.param_popup = Some(ParamPopup {
                    script,
                    path: path.to_vec(),
                    kind: PopupKind::Page,
                    anchor: field,
                });
                env.play_ui_sound("tap.wav");
                true
            }
        }
    }

    fn start_recording(&mut self, env: &mut UiEnv) {
        let Some(sid) = self.selected_id() else {
            return;
        };
        let count = self
            .project
            .page()
            .sprite(&sid)
            .map(|s| s.sounds.len())
            .unwrap_or(0);
        if count >= 6 {
            self.flash("A character can record at most 6 sounds.");
            return;
        }
        // Official Record.appear stops running scripts and opens the modal;
        // recording starts only when the record button is pressed.
        self.runtime.stop_all(&mut self.project);
        self.record = true;
        self.record_trim = None;
        self.record_play = None;
        env.play_ui_sound("tap.wav");
    }

    // -----------------------------------------------------------------
    // Overlays and modals
    // -----------------------------------------------------------------

    fn render_active_overlay(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        if let Some(mut paint) = self.paint.take() {
            match paint.ui(painter, view, input, env) {
                PaintResult::None => self.paint = Some(paint),
                PaintResult::Cancel => {
                    self.ignore_release = true;
                    env.play_ui_sound("exittap.wav");
                }
                PaintResult::Save(out) => {
                    self.ignore_release = true;
                    self.apply_paint(out, env);
                }
            }
            return;
        }
        if let Some(mut lib) = self.library.take() {
            match lib.ui(painter, view, input, env) {
                LibraryAction::None => self.library = Some(lib),
                LibraryAction::Close => {
                    self.ignore_release = true;
                    env.play_ui_sound("exittap.wav");
                }
                LibraryAction::AddCharacter(item) => {
                    self.ignore_release = true;
                    let before = self.capture_history();
                    self.runtime.stop_all(&mut self.project);
                    let sid = self.project.page_mut().add_character(
                        &item.md5,
                        &item.name,
                        item.width,
                        item.height,
                    );
                    self.select_sprite(Some(sid));
                    if let Some(before) = before {
                        self.commit_history(before);
                    }
                    self.mark_dirty();
                    env.play_ui_sound("entertap.wav");
                }
                LibraryAction::AddBackground(item) => {
                    self.ignore_release = true;
                    let before = self.capture_history();
                    self.runtime.stop_all(&mut self.project);
                    if item.md5 == "none" {
                        self.project.page_mut().background = None;
                    } else {
                        self.project.page_mut().background = Some(item.md5.clone());
                    }
                    if let Some(before) = before {
                        self.commit_history(before);
                    }
                    self.mark_dirty();
                    env.play_ui_sound("entertap.wav");
                }
                LibraryAction::PaintBackground(selected) => {
                    self.ignore_release = true;
                    self.runtime.stop_all(&mut self.project);
                    self.open_paint_background_from(env, selected.as_ref().map(|it| it.md5.as_str()));
                }
                LibraryAction::PaintCharacter(item) => {
                    self.ignore_release = true;
                    self.runtime.stop_all(&mut self.project);
                    self.paint = Some(PaintSession::new_library_character(
                        env.store,
                        &self.project_id,
                        item.as_ref(),
                    ));
                    env.play_ui_sound("tap.wav");
                }
            }
            return;
        }
        if self.record {
            self.draw_record_overlay(painter, view, input, env);
            return;
        }
        if self.text_editor.is_some() {
            self.render_text_editor(painter, view, input, env);
            return;
        }
        if let Some(cf) = self.confirm.take() {
            match confirm_window(painter, view, input, &cf) {
                ConfirmResult::Pending => {
                    self.confirm = Some(cf);
                }
                ConfirmResult::Cancel => {
                    env.play_ui_sound("tap.wav");
                }
                ConfirmResult::Yes => {
                    self.apply_confirm(cf.kind, env);
                }
            }
            return;
        }
        if let Some(mut vm) = self.value_modal.take() {
            let res = text_input_modal(
                painter,
                view,
                input,
                env.ctx,
                "block-param",
                &vm.title,
                &vm.hint,
                &mut vm.buf,
                "OK",
                "Cancel",
            );
            match res {
                TextModalResult::Open => self.value_modal = Some(vm),
                TextModalResult::Cancelled => {
                    env.play_ui_sound("tap.wav");
                }
                TextModalResult::Submitted(v) => {
                    self.apply_value_modal(&vm, &v, env);
                }
            }
            return;
        }
        if self.param_popup.is_some() {
            self.draw_param_popup(painter, view, input, env);
        }
    }

    fn draw_param_popup(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        let Some(popup) = self.param_popup.clone() else {
            return;
        };
        let sides = 44.0f32;
        dim_layer(painter, view, 40);
        let options = self.popup_options(&popup);
        let row_h = 30.0f32;
        let w = options
            .iter()
            .map(|(l, _)| l.chars().count() as f32 * 8.0 + 48.0)
            .fold(120.0f32, f32::max)
            .min(240.0);
        let h = options.len() as f32 * row_h + 12.0;
        let x = popup.anchor.min.x.clamp(6.0, 1024.0 - w - 6.0);
        let mut y = popup.anchor.max.y + 4.0;
        if y + h > 760.0 {
            y = (popup.anchor.min.y - h - 4.0).max(4.0);
        }
        let _ = sides;
        gfx::rounded_rect(
            painter,
            view,
            x + 2.0,
            y + 3.0,
            w,
            h,
            12.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 45),
            None,
        );
        gfx::rounded_rect(
            painter,
            view,
            x,
            y,
            w,
            h,
            12.0,
            Color32::WHITE,
            Some((2.0, Color32::from_rgb(150, 120, 88))),
        );
        let mut clicked: Option<Arg> = None;
        let mut hovered = false;
        for (i, (label, arg)) in options.iter().enumerate() {
            let rr = gfx::vrect(x + 4.0, y + 6.0 + i as f32 * row_h, w - 8.0, row_h);
            let p = input.ptr;
            let hov = p.map(|p| gfx::hit(rr, p)).unwrap_or(false);
            if hov {
                hovered = true;
                gfx::rounded_rect(
                    painter,
                    view,
                    rr.min.x,
                    rr.min.y,
                    rr.width(),
                    rr.height(),
                    8.0,
                    Color32::from_rgb(255, 238, 198),
                    None,
                );
            }
            if popup.kind == PopupKind::Message {
                let color = gfx::hex_color(label);
                gfx::rounded_rect(
                    painter,
                    view,
                    rr.min.x + 8.0,
                    rr.center().y - 9.0,
                    18.0,
                    18.0,
                    5.0,
                    color,
                    Some((1.3, Color32::from_rgb(130, 110, 90))),
                );
                gfx::text(
                    painter,
                    view,
                    rr.min.x + 34.0,
                    rr.center().y,
                    Align2::LEFT_CENTER,
                    label,
                    13.0,
                    Color32::from_rgb(60, 48, 36),
                    true,
                );
            } else {
                gfx::text(
                    painter,
                    view,
                    rr.center().x,
                    rr.center().y,
                    Align2::CENTER_CENTER,
                    label,
                    13.5,
                    Color32::from_rgb(60, 48, 36),
                    true,
                );
            }
            if input.released && hov {
                clicked = Some(arg.clone());
            }
        }
        if let Some(arg) = clicked {
            self.apply_popup_choice(&popup, arg, env);
            self.param_popup = None;
            return;
        }
        if input.released || input.key_pressed(Key::Escape) {
            let inside = input
                .ptr
                .map(|p| {
                    let boxr = gfx::vrect(x, y, w, h);
                    gfx::hit(boxr, p)
                })
                .unwrap_or(false);
            if !inside || input.key_pressed(Key::Escape) || !hovered {
                self.param_popup = None;
            }
        }
    }

    fn popup_options(&self, popup: &ParamPopup) -> Vec<(String, Arg)> {
        match popup.kind {
            PopupKind::Message => MESSAGE_COLORS
                .iter()
                .map(|c| ((*c).to_string(), Arg::Str((*c).to_string())))
                .collect(),
            PopupKind::Speed => (0..=2)
                .map(|i| (format!("Speed {}", i + 1), Arg::Num(i as f64)))
                .collect(),
            PopupKind::Page => self
                .project
                .data
                .pages
                .iter()
                .map(|p| (format!("Page {}", p.num), Arg::Num(p.num as f64)))
                .collect(),
            PopupKind::UserSound => {
                let count = self.selected_sprite().map(|s| s.sounds.len()).unwrap_or(0);
                (0..count)
                    .map(|i| (format!("Sound {}", i + 1), Arg::Num(i as f64)))
                    .collect()
            }
        }
    }

    fn apply_popup_choice(&mut self, popup: &ParamPopup, arg: Arg, env: &mut UiEnv) {
        let before = self.capture_history();
        let mut changed = false;
        if let Some(scripts) = self.mutable_scripts() {
            if let Some(script) = scripts.get_mut(popup.script) {
                if let Some(b) = find_block_mut(script, &popup.path) {
                    if b.arg != arg {
                        b.arg = arg;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            if let Some(before) = before {
                self.commit_history(before);
            }
            self.mark_dirty();
            env.play_ui_sound("tap.wav");
        }
    }

    fn apply_value_modal(&mut self, vm: &ValueModal, raw: &str, env: &mut UiEnv) {
        let Some(cur) = self.selected_sprite() else {
            return;
        };
        let Some(block_kind) = cur
            .scripts
            .get(vm.script)
            .and_then(|s| find_block(s, &vm.path))
            .map(|b| b.kind)
        else {
            return;
        };
        let mut ok = true;
        let new_arg = if vm.is_text {
            let text: String = raw.trim().chars().take(24).collect();
            Arg::Str(text)
        } else {
            match raw.trim().parse::<f64>() {
                Ok(mut n) if n.is_finite() => {
                    if let Some((lo, hi)) = block_kind.bounds() {
                        n = n.clamp(lo, hi);
                    }
                    if n == 0.0 {
                        n = 0.0;
                    }
                    let rounded = n.round();
                    if (n - rounded).abs() < 1e-9 {
                        n = rounded;
                    }
                    Arg::Num(n)
                }
                _ => {
                    ok = false;
                    Arg::Null
                }
            }
        };
        if !ok {
            env.play_ui_sound("tap.wav");
            return;
        }
        let before = self.capture_history();
        let mut changed = false;
        if let Some(scripts) = self.mutable_scripts() {
            if let Some(script) = scripts.get_mut(vm.script) {
                if let Some(block) = find_block_mut(script, &vm.path) {
                    if block.arg != new_arg {
                        block.arg = new_arg;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            if let Some(before) = before {
                self.commit_history(before);
            }
            self.mark_dirty();
        }
        env.play_ui_sound("tap.wav");
    }

    /// Official inline text box (`form.activetextbox`): blue panel anchored
    /// above the text sprite with a white rounded input, AAA size and paint-can
    /// colour buttons, and fly-out size/colour rows.
    fn render_text_editor(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        let Some(mut st) = self.text_editor.take() else {
            return;
        };
        let Some(spr) = self.project.page().sprite(&st.sprite_id).cloned() else {
            self.text_editor = Some(st);
            return;
        };
        // Official setTextBox: -10 + 240 - round(470/2) + globalx(stage) = 283.
        let panel_x = STAGE_X + 1.0 - 5.0;
        let panel_w = 486.0;
        let text_h = gfx::measure(env.ctx, view, "Ag", st.fontsize, true).y;
        let input_h = (st.fontsize + 10.0).max(text_h + 6.0).max(28.0);
        let actions_y_rel = 5.0 + input_h + 5.0;
        let actions_h = 66.0;
        let menu_h = match st.menu {
            TextMenu::None => 0.0,
            TextMenu::Size => 80.0,
            TextMenu::Color => 54.0,
        };
        let panel_h = actions_y_rel + actions_h + menu_h + 5.0;
        // No vertical clamp: the panel stays anchored to the sprite.
        let panel_y = STAGE_Y + 1.0 + spr.y - spr.cy * spr.scale - 10.0;
        let panel = gfx::vrect(panel_x, panel_y, panel_w, panel_h);

        // Keyboard: Enter commits (blur). Escape only dismisses a menu; the
        // official editor has no Escape-cancel semantics for the text itself.
        if input.key_pressed(Key::Escape) {
            if st.menu != TextMenu::None {
                st.menu = TextMenu::None;
                self.text_editor = Some(st);
                return;
            }
        }
        if input.key_pressed(Key::Enter) {
            self.swallow_release = input.down;
            self.finish_text_editor(st, true, env);
            return;
        }

        let field = gfx::vrect(panel_x + 3.0, panel_y + 5.0, panel_w - 6.0, input_h);
        let actions_y = panel_y + actions_y_rel;
        let size_btn = gfx::vrect(panel_x + 10.0, actions_y, 100.0, 66.0);
        let color_btn = gfx::vrect(panel_x + 400.0, actions_y, 84.0, 66.0);
        let row_y = actions_y + actions_h;

        // Pointer interactions on the panel; clicking outside commits, like
        // the original input blur handler.
        if let (Some(p), true) = (input.ptr, input.pressed) {
            if !gfx::hit(panel, p) {
                self.swallow_release = true;
                self.finish_text_editor(st, true, env);
                return;
            }
            let mut handled = false;
            if gfx::hit(size_btn, p) {
                st.menu = if st.menu == TextMenu::Size {
                    TextMenu::None
                } else {
                    TextMenu::Size
                };
                env.play_ui_sound("tap.wav");
                handled = true;
            } else if gfx::hit(color_btn, p) {
                st.menu = if st.menu == TextMenu::Color {
                    TextMenu::None
                } else {
                    TextMenu::Color
                };
                env.play_ui_sound("tap.wav");
                handled = true;
            }
            if !handled {
                match st.menu {
                    TextMenu::Size => {
                        for (i, size) in TEXT_SIZES.iter().enumerate() {
                            let item = text_size_item_rect(panel_x, row_y, i);
                            if gfx::hit(item, p) {
                                st.fontsize = *size;
                                env.play_ui_sound("tap.wav");
                                break;
                            }
                        }
                    }
                    TextMenu::Color => {
                        for (i, hex) in TEXT_COLORS.iter().enumerate() {
                            let cell =
                                gfx::vrect(panel_x + 3.0 + i as f32 * 48.0, row_y, 48.0, 54.0);
                            if gfx::hit(cell, p) {
                                st.color = (*hex).to_string();
                                env.play_ui_sound("splash.wav");
                                break;
                            }
                        }
                    }
                    TextMenu::None => {}
                }
            }
        }

        // Panel shell, then input field and action/menus.
        paint_text_panel(painter, view, panel);
        gfx::rounded_rect(
            painter,
            view,
            field.min.x,
            field.min.y,
            field.width(),
            field.height(),
            8.0,
            Color32::WHITE,
            Some((2.0, Color32::from_rgb(53, 94, 124))),
        );
        let select_all = st.focus_ready;
        st.focus_ready = false;
        inline_text_edit(
            env.ctx,
            view,
            field,
            "editor-text",
            &mut st.buf,
            st.fontsize,
            gfx::hex_color(&st.color),
            true,
            select_all,
        );
        if st.buf.chars().count() > 50 {
            st.buf = st.buf.chars().take(50).collect();
        }
        if st.buf.contains('\n') || st.buf.contains('\r') {
            st.buf = st
                .buf
                .chars()
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .collect();
        }

        // AAA / paint can icons stay visible; the active one uses On art.
        let size_asset = if st.menu == TextMenu::Size {
            "assets/ui/WordSizeOn.svg"
        } else {
            "assets/ui/WordSizeOff.svg"
        };
        let color_asset = if st.menu == TextMenu::Color {
            "assets/ui/PaintcanOn.svg"
        } else {
            "assets/ui/PaintcanOff.svg"
        };
        let _ = env.draw_builtin(
            painter,
            view,
            size_asset,
            size_btn.min.x,
            size_btn.min.y,
            size_btn.width(),
            size_btn.height(),
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            color_asset,
            color_btn.min.x,
            color_btn.min.y,
            color_btn.width(),
            color_btn.height(),
            Color32::WHITE,
        );

        match st.menu {
            TextMenu::None => {}
            TextMenu::Size => {
                for (i, size) in TEXT_SIZES.iter().enumerate() {
                    let item = text_size_item_rect(panel_x, row_y, i);
                    let cx = item.center().x;
                    let baseline = row_y + 71.0;
                    let display = TEXT_SIZE_DISPLAY[i];
                    gfx::text(
                        painter,
                        view,
                        cx + 1.6,
                        baseline + 2.4,
                        Align2::CENTER_BOTTOM,
                        "A",
                        display,
                        Color32::from_rgb(28, 43, 56),
                        true,
                    );
                    let selected = (st.fontsize - *size).abs() < 0.5;
                    gfx::text(
                        painter,
                        view,
                        cx,
                        baseline,
                        Align2::CENTER_BOTTOM,
                        "A",
                        display,
                        if selected {
                            Color32::from_rgb(255, 204, 0)
                        } else {
                            Color32::WHITE
                        },
                        true,
                    );
                }
            }
            TextMenu::Color => {
                for (i, hex) in TEXT_COLORS.iter().enumerate() {
                    let cell = gfx::vrect(panel_x + 3.0 + i as f32 * 48.0, row_y, 48.0, 54.0);
                    let cx = cell.center().x;
                    let cy = row_y + 28.0;
                    let c = gfx::hex_color(hex);
                    gfx::circle(
                        painter,
                        view,
                        cx,
                        cy + 2.4,
                        20.0,
                        Color32::from_rgba_unmultiplied(20, 30, 38, 75),
                        None,
                    );
                    gfx::circle(
                        painter,
                        view,
                        cx,
                        cy,
                        20.0,
                        Color32::from_rgb(112, 118, 122),
                        None,
                    );
                    gfx::circle(
                        painter,
                        view,
                        cx,
                        cy,
                        19.0,
                        Color32::from_rgb(213, 217, 219),
                        None,
                    );
                    gfx::circle(
                        painter,
                        view,
                        cx,
                        cy,
                        17.3,
                        c,
                        Some((1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 85))),
                    );
                    let selected = st.color.eq_ignore_ascii_case(hex);
                    if selected {
                        draw_text_splash(painter, view, env, cell, hex);
                    }
                }
            }
        }

        self.text_editor = Some(st);
    }

    fn finish_text_editor(&mut self, st: TextEditorState, commit: bool, env: &mut UiEnv) {
        let blank = st.buf.trim().is_empty();
        if commit && !blank {
            let mut h = st.fontsize * 1.35;
            if let Some(spr) = self.project.page_mut().sprite_mut(&st.sprite_id) {
                if let Some(t) = &mut spr.text {
                    t.text = st.buf.clone();
                    t.color = st.color.clone();
                    t.fontsize = st.fontsize;
                    if h <= 0.0 {
                        h = st.fontsize * 1.35;
                    }
                    spr.h = h;
                    spr.cy = (h * 0.5).floor().max(1.0);
                }
            }
            let changed = st.is_new
                || st.buf != st.original_text
                || !st.color.eq_ignore_ascii_case(&st.original_color)
                || (st.fontsize - st.original_fontsize).abs() > 0.01;
            if changed {
                if let Some(before) = st.history.clone() {
                    self.commit_history(before);
                }
                self.mark_dirty();
                env.play_ui_sound("entertap.wav");
            } else {
                env.play_ui_sound("tap.wav");
            }
            self.selected = Some(st.sprite_id);
            return;
        }
        if st.is_new {
            // Empty/cancelled new text: remove the placeholder sprite and
            // restore the page's text cursor exactly as before insertion.
            let page = self.project.page_mut();
            page.sprites.retain(|s| s.id != st.sprite_id);
            if page.last_sprite.as_deref() == Some(st.sprite_id.as_str()) {
                page.last_sprite = page.sprites.first().map(|s| s.id.clone());
            }
            page.text_start_at = st.original_text_start;
            self.selected = None;
            self.ensure_selected();
            env.play_ui_sound("exittap.wav");
            return;
        }
        if commit && blank {
            // Clearing an existing text deletes it, matching original
            // `Sprite.unfocusText -> noChars -> deleteText`.
            let delta = st.original_fontsize * 1.35;
            let page = self.project.page_mut();
            page.sprites.retain(|s| s.id != st.sprite_id);
            if page.last_sprite.as_deref() == Some(st.sprite_id.as_str()) {
                page.last_sprite = page.sprites.first().map(|s| s.id.clone());
            }
            page.text_start_at = if st.original_y + delta > 360.0 {
                36.0
            } else {
                st.original_y
            };
            self.selected = None;
            self.ensure_selected();
            if let Some(before) = st.history.clone() {
                self.commit_history(before);
            }
            self.mark_dirty();
            env.play_ui_sound("exittap.wav");
            return;
        }
        // Cancel editing an existing text: the model was never modified.
        self.selected = Some(st.sprite_id);
        env.play_ui_sound("exittap.wav");
    }

    fn apply_paint(&mut self, out: PaintOutput, env: &mut UiEnv) {
        let before = self.capture_history();
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        match out.kind {
            super::paint::PaintKind::Character => {
                let filename = format!("custom_char_{millis}.svg");
                if let Err(e) =
                    env.store
                        .store_media(&self.project_id, "characters", &filename, &out.svg)
                {
                    self.flash(format!("Could not save painted character: {e}"));
                    return;
                }
                self.runtime.stop_all(&mut self.project);
                if let Some(sid) = &out.sprite_id {
                    if let Some(spr) = self.project.page_mut().sprite_mut(sid) {
                        spr.md5 = Some(filename);
                        spr.w = out.w;
                        spr.h = out.h;
                        spr.cx = (out.w / 2.0).floor().max(1.0);
                        spr.cy = (out.h / 2.0).floor().max(1.0);
                        if !out.name.is_empty() {
                            spr.name = out.name;
                        }
                        let s = spr.clamp_scale(spr.scale);
                        spr.scale = s;
                    }
                } else {
                    let name = if out.name.is_empty() {
                        "My Character".to_string()
                    } else {
                        out.name
                    };
                    let sid = self
                        .project
                        .page_mut()
                        .add_character(&filename, &name, out.w, out.h);
                    self.select_sprite(Some(sid));
                }
                if let Some(before) = before.clone() {
                    self.commit_history(before);
                }
                self.mark_dirty();
                env.play_ui_sound("entertap.wav");
            }
            super::paint::PaintKind::Background => {
                let filename = format!("custom_bg_{millis}.svg");
                if let Err(e) =
                    env.store
                        .store_media(&self.project_id, "backgrounds", &filename, &out.svg)
                {
                    self.flash(format!("Could not save painted background: {e}"));
                    return;
                }
                self.runtime.stop_all(&mut self.project);
                self.project.page_mut().background = Some(filename);
                if let Some(before) = before {
                    self.commit_history(before);
                }
                self.mark_dirty();
                env.play_ui_sound("entertap.wav");
            }
        }
    }

    fn finish_record_take(&mut self, env: &mut UiEnv) {
        if env.recorder.is_recording() {
            if let Some((samples, sample_rate)) = env.recorder.stop_samples() {
                self.record_trim = Some(RecordTrim {
                    samples,
                    sample_rate,
                });
            }
        }
    }

    fn save_record_take(&mut self, env: &mut UiEnv) {
        self.finish_record_take(env);
        let Some(trim) = self.record_trim.take() else {
            return;
        };
        let Some(wav) = Recorder::encode_trimmed(&trim.samples, trim.sample_rate, 0.0, 1.0) else {
            self.flash("No sound was captured.");
            return;
        };
        let before = self.capture_history();
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let filename = format!("rec_{millis}.wav");
        match env.store.store_media(&self.project_id, "sounds", &filename, &wav) {
            Ok(_) => {
                if let Some(sid) = self.selected_id() {
                    if let Some(spr) = self.project.page_mut().sprite_mut(&sid) {
                        if spr.sounds.len() < 6 {
                            spr.sounds.push(filename);
                        }
                    }
                }
                if let Some(before) = before {
                    self.commit_history(before);
                }
                self.category = 3;
                self.mark_dirty();
                env.play_ui_sound("entertap.wav");
            }
            Err(e) => {
                self.flash(format!("Could not save recording: {e}"));
            }
        }
    }

    /// Official Record.js + editormodal.css modal: 241 x 219 px panel at
    /// (410, 246), #f9f9f9, 6 px radius, blue gradient toolbar with mic +
    /// check; 13-bar volume meter; record/stop/play toggle buttons.
    fn draw_record_overlay(
        &mut self,
        painter: &Painter,
        view: View,
        input: &FrameInput,
        env: &mut UiEnv,
    ) {
        dim_layer(painter, view, 204); // backdrop black 0.8
        let modal = gfx::vrect(409.6, 245.8, 241.0, 219.0);
        gfx::rounded_rect(
            painter,
            view,
            modal.min.x,
            modal.min.y,
            modal.width(),
            modal.height(),
            6.0,
            Color32::from_rgb(249, 249, 249),
            Some((1.0, Color32::from_rgb(153, 153, 153))),
        );
        // Blue gradient toolbar (#67afe5 -> #4682b5), 239 x 66 at the top.
        let toolbar = gfx::vrect(modal.min.x + 1.0, modal.min.y + 1.0, 239.0, 66.0);
        let steps = 22;
        for k in 0..steps {
            let t = k as f32 / (steps - 1) as f32;
            let c = Color32::from_rgb(
                (0x67 as f32 + (0x46 - 0x67) as f32 * t) as u8,
                (0xaf as f32 + (0x82 - 0xaf) as f32 * t) as u8,
                (0xe5 as f32 + (0xb5 - 0xe5) as f32 * t) as u8,
            );
            let y = toolbar.min.y + t * toolbar.height();
            let h = toolbar.height() / steps as f32 + 0.5;
            painter.rect_filled(view.rect(toolbar.min.x, y, toolbar.width(), h), 0.0, c);
        }
        // Rounded top corners mask + borders.
        let _ = env.draw_builtin(
            painter,
            view,
            "assets/lib/mic.svg",
            modal.min.x + 6.0,
            modal.min.y + 1.0,
            45.0,
            65.0,
            Color32::WHITE,
        );
        let ok_r = gfx::vrect(modal.max.x - 54.0, modal.min.y + 10.0, 44.0, 44.0);
        let ok_down = input.down && input.ptr.map(|p| gfx::hit(ok_r, p)).unwrap_or(false);
        let _ = env.draw_builtin(
            painter,
            view,
            if ok_down { "assets/paint/okPressed.svg" } else { "assets/paint/ok.svg" },
            ok_r.min.x,
            ok_r.min.y,
            ok_r.width(),
            ok_r.height(),
            Color32::WHITE,
        );
        // Border and white lip under toolbar.
        gfx::rect(
            painter,
            view,
            toolbar.min.x,
            toolbar.max.y,
            toolbar.width(),
            1.0,
            Color32::WHITE,
            None,
        );
        painter.rect_stroke(
            view.rect(toolbar.min.x, toolbar.min.y, toolbar.width(), toolbar.height()),
            0.0,
            egui::Stroke::new(1.0 * view.scale, Color32::from_rgb(70, 130, 181)),
            egui::StrokeKind::Inside,
        );

        // Sound box (239 x 151) below the toolbar, left 20.
        let box_x = modal.min.x + 20.0;
        let box_y = modal.min.y + 67.0;
        let recording = env.recorder.is_recording();
        let elapsed = env.recorder.elapsed_seconds();
        let level = if recording {
            env.recorder.current_level().clamp(0.0, 1.0).sqrt()
        } else {
            0.0
        };
        let on_bars = (level * 13.0).round() as usize;
        // .soundvolume: 197 x 44, 13 indicators 13px wide + 2px margins.
        for i in 0..13 {
            let x = box_x + 4.0 + i as f32 * 15.0;
            let y = box_y + 20.0;
            gfx::rounded_rect(
                painter,
                view,
                x,
                y,
                13.0,
                44.0,
                3.0,
                Color32::WHITE,
                Some((1.0, Color32::from_rgba_unmultiplied(200, 200, 200, 70))),
            );
            gfx::rounded_rect(
                painter,
                view,
                x + 1.0,
                y + 1.0,
                11.0,
                42.0,
                3.0,
                if i < on_bars {
                    Color32::from_rgb(140, 198, 63)
                } else {
                    Color32::from_rgb(179, 179, 179)
                },
                None,
            );
        }
        // .soundcontrols: record, stop, play 45 x 45 buttons with 10px margins.
        let ctrl_y = box_y + 20.0 + 44.0 + 12.0;
        let record_r = gfx::vrect(box_x + 5.0, ctrl_y, 45.0, 45.0);
        let stop_r = gfx::vrect(box_x + 5.0 + 45.0 + 20.0, ctrl_y, 45.0, 45.0);
        let play_r = gfx::vrect(box_x + 5.0 + 2.0 * (45.0 + 20.0), ctrl_y, 45.0, 45.0);
        let ptr = input.ptr;
        let hover = |r: Rect| ptr.map(|p| gfx::hit(r, p)).unwrap_or(false);
        let play_handle = self.record_play;
        let playing = play_handle
            .map(|h| env.audio.borrow_mut().is_playing(h))
            .unwrap_or(false);
        let _ = env.draw_builtin(
            painter,
            view,
            if recording {
                "assets/lib/recordon.svg"
            } else if input.down && hover(record_r) {
                "assets/lib/recordon.svg"
            } else {
                "assets/lib/recordoff.svg"
            },
            record_r.min.x,
            record_r.min.y,
            45.0,
            45.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            if recording {
                "assets/lib/stopoff.svg"
            } else if input.down && hover(stop_r) {
                "assets/lib/stopon.svg"
            } else {
                "assets/lib/stopoff.svg"
            },
            stop_r.min.x,
            stop_r.min.y,
            45.0,
            45.0,
            Color32::WHITE,
        );
        let _ = env.draw_builtin(
            painter,
            view,
            if playing {
                "assets/lib/playon.svg"
            } else if input.down && hover(play_r) {
                "assets/lib/playon.svg"
            } else {
                "assets/lib/playoff.svg"
            },
            play_r.min.x,
            play_r.min.y,
            45.0,
            45.0,
            Color32::WHITE,
        );

        // 30 s automatic stop.
        if recording && elapsed >= 30.0 {
            self.finish_record_take(env);
        }

        let mut save = false;
        let mut cancel = false;
        if input.released {
            if let Some(p) = ptr {
                if gfx::hit(ok_r, p) {
                    save = true;
                } else if gfx::hit(record_r, p) {
                    if env.recorder.is_recording() {
                        self.finish_record_take(env);
                        env.play_ui_sound("tap.wav");
                    } else {
                        // Official stops preview playback before recording;
                        // recording again replaces the pending take.
                        if let Some(h) = self.record_play.take() {
                            env.audio.borrow_mut().stop_handle(h);
                        }
                        self.record_trim = None;
                        match env.recorder.start() {
                            Ok(()) => env.play_ui_sound("keydown.wav"),
                            Err(e) => {
                                self.flash(format!("Microphone unavailable: {e}"));
                                env.play_ui_sound("tap.wav");
                            }
                        }
                    }
                } else if gfx::hit(stop_r, p) {
                    if env.recorder.is_recording() {
                        self.finish_record_take(env);
                        env.play_ui_sound("tap.wav");
                    } else if let Some(h) = self.record_play.take() {
                        env.audio.borrow_mut().stop_handle(h);
                    }
                } else if gfx::hit(play_r, p) {
                    if env.recorder.is_recording() {
                        // Official stops the preview before starting to record;
                        // here play is disabled while live recording.
                    } else if let Some(trim) = &self.record_trim {
                        if let Some(wav) =
                            Recorder::encode_trimmed(&trim.samples, trim.sample_rate, 0.0, 1.0)
                        {
                            let h = env.audio.borrow_mut().play_bytes(wav);
                            self.record_play = h;
                        }
                    }
                }
            }
        }
        if input.key_pressed(Key::Escape) {
            cancel = true;
        }
        if input.key_pressed(Key::Enter) {
            save = true;
        }
        if cancel {
            if env.recorder.is_recording() {
                env.recorder.cancel();
            }
            if let Some(h) = self.record_play.take() {
                env.audio.borrow_mut().stop_handle(h);
            }
            self.record_trim = None;
            self.record = false;
            env.play_ui_sound("exittap.wav");
            return;
        }
        if save {
            if let Some(h) = self.record_play.take() {
                env.audio.borrow_mut().stop_handle(h);
            }
            self.record = false;
            self.save_record_take(env);
        }
    }

    #[allow(dead_code)]
    fn apply_confirm(&mut self, kind: ConfirmKind, env: &mut UiEnv) {
        match kind {
            ConfirmKind::DeleteSprite(sid) => {
                let mut removed = false;
                let mut too_few = false;
                {
                    let page = self.project.page_mut();
                    if let Some(pos) = page.sprites.iter().position(|s| s.id == sid) {
                        if page.sprites.len() > 1 {
                            page.sprites.remove(pos);
                            if page.last_sprite.as_deref() == Some(sid.as_str()) {
                                page.last_sprite = page.sprites.first().map(|s| s.id.clone());
                            }
                            removed = true;
                        } else {
                            too_few = true;
                        }
                    }
                }
                if removed {
                    if self.selected.as_deref() == Some(sid.as_str()) {
                        self.selected = None;
                    }
                    self.runtime.stop_all(&mut self.project);
                    self.ensure_selected();
                    self.mark_dirty();
                    env.play_ui_sound("cut.wav");
                } else if too_few {
                    self.flash("A page needs at least one character; use Clear in paint instead.");
                }
            }
        }
    }

    fn draw_notice(&self, painter: &Painter, view: View) {
        let Some((msg, at)) = &self.notice else {
            return;
        };
        if at.elapsed().as_secs_f32() > 3.4 {
            return;
        }
        let w = (msg.chars().count() as f32 * 7.6 + 44.0).clamp(160.0, 620.0);
        let r = gfx::vrect(512.0 - w / 2.0, 716.0, w, 36.0);
        gfx::rounded_rect(
            painter,
            view,
            r.min.x,
            r.min.y,
            w,
            36.0,
            12.0,
            Color32::from_rgb(42, 54, 68),
            Some((1.5, Color32::from_rgb(210, 220, 230))),
        );
        gfx::text(
            painter,
            view,
            r.center().x,
            r.center().y,
            Align2::CENTER_CENTER,
            msg,
            14.0,
            Color32::WHITE,
            true,
        );
    }
}

// ---------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------

/// Convert a rasterized sprite into the original workspace watermark look:
/// white fills with `#B3B3B3` silhouette and inner-contrast line work.
fn watermark_raster(img: crate::assets::RasterImage) -> crate::assets::RasterImage {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 || img.pixels.len() < w * h * 4 {
        return img;
    }
    let alpha = |x: usize, y: usize| -> u8 { img.pixels[(y * w + x) * 4 + 3] };
    let rgb = |x: usize, y: usize| -> (i32, i32, i32) {
        let i = (y * w + x) * 4;
        let a = img.pixels[i + 3] as f32;
        if a < 1.0 {
            (0, 0, 0)
        } else {
            (
                (img.pixels[i] as f32 * 255.0 / a) as i32,
                (img.pixels[i + 1] as f32 * 255.0 / a) as i32,
                (img.pixels[i + 2] as f32 * 255.0 / a) as i32,
            )
        }
    };
    let mut edges = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let a = alpha(x, y);
            if a < 10 {
                continue;
            }
            let mut edge = false;
            'neighbours: for (dx, dy) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    edge = true;
                    break 'neighbours;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                let na = alpha(nx, ny);
                if na == 0 || (na as f32) < a as f32 * 0.35 {
                    edge = true;
                    break 'neighbours;
                }
                if na >= 10 {
                    let (r1, g1, b1) = rgb(x, y);
                    let (r2, g2, b2) = rgb(nx, ny);
                    let diff = (r1 - r2).abs() + (g1 - g2).abs() + (b1 - b2).abs();
                    if diff > 170 {
                        edge = true;
                        break 'neighbours;
                    }
                }
            }
            if edge {
                edges[y * w + x] = true;
            }
        }
    }
    // Thicken the line work by one pixel so it reads like the SVG stroke.
    let mut thick = edges.clone();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            if edges[y * w + x] {
                continue;
            }
            let near = edges[(y - 1) * w + x]
                || edges[(y + 1) * w + x]
                || edges[y * w + x - 1]
                || edges[y * w + x + 1];
            if near {
                thick[y * w + x] = true;
            }
        }
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let a = alpha(x, y);
            if a < 10 {
                continue;
            }
            let v: u32 = if thick[y * w + x] { 179 } else { 255 };
            let i = (y * w + x) * 4;
            let pm = (v * a as u32 / 255) as u8;
            out[i] = pm;
            out[i + 1] = pm;
            out[i + 2] = pm;
            out[i + 3] = a;
        }
    }
    crate::assets::RasterImage {
        width: img.width,
        height: img.height,
        logical_width: img.logical_width,
        logical_height: img.logical_height,
        pixels: out,
    }
}

fn draw_sequence(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    project_id: &str,
    seq: &[Block],
    script_idx: usize,
    prefix: &mut Vec<usize>,
    active: &[(usize, Vec<usize>)],
) {
    for (i, b) in seq.iter().enumerate() {
        prefix.push(i);
        let highlight = active
            .iter()
            .any(|(si, p)| *si == script_idx && p.as_slice() == prefix.as_slice());
        draw_block_full(
            painter,
            view,
            env,
            project_id,
            b,
            b.dx,
            SCRIPTS_Y + b.dy,
            1.0,
            BlockDrawMode {
                palette: false,
                shadow: true,
                highlight,
                arg_labels_only: false,
            },
        );
        if is_cblock_kind(b.kind) && !b.inside.is_empty() {
            draw_sequence(
                painter, view, env, project_id, &b.inside, script_idx, prefix, active,
            );
        }
        prefix.pop();
    }
}

fn draw_stack_preview(
    painter: &Painter,
    view: View,
    env: &mut UiEnv,
    project_id: &str,
    seq: &[Block],
    prefix: &mut Vec<usize>,
) {
    for (i, b) in seq.iter().enumerate() {
        prefix.push(i);
        draw_block_full(
            painter,
            view,
            env,
            project_id,
            b,
            b.dx,
            SCRIPTS_Y + b.dy,
            1.0,
            BlockDrawMode {
                palette: false,
                shadow: true,
                highlight: false,
                arg_labels_only: false,
            },
        );
        if is_cblock_kind(b.kind) && !b.inside.is_empty() {
            draw_stack_preview(painter, view, env, project_id, &b.inside, prefix);
        }
        prefix.pop();
    }
}

fn restore_stack(scripts: &mut Vec<Script>, script_idx: usize, path: &[usize], stack: &[Block]) {
    if script_idx >= scripts.len() {
        scripts.push(stack.to_vec());
        return;
    }
    if path.len() <= 1 {
        let at = path
            .first()
            .copied()
            .unwrap_or(0)
            .min(scripts[script_idx].len());
        scripts[script_idx].splice(at..at, stack.iter().cloned());
        return;
    }
    let parent_path = &path[..path.len() - 1];
    let at = path.last().copied().unwrap_or(0);
    if let Some(parent) = find_block_mut(&mut scripts[script_idx], parent_path) {
        let at = at.min(parent.inside.len());
        parent.inside.splice(at..at, stack.iter().cloned());
    } else {
        scripts.push(stack.to_vec());
    }
}

// ---------------------------------------------------------------------------
// egui modal windows
// ---------------------------------------------------------------------------

fn paint_text_panel(painter: &Painter, view: View, r: Rect) {
    let rad = 10.0f32;
    let mut pts: Vec<Pos2> = Vec::new();
    let push = |pts: &mut Vec<Pos2>, x: f32, y: f32| pts.push(view.pt(x, y));
    push(&mut pts, r.min.x, r.min.y);
    push(&mut pts, r.max.x, r.min.y);
    let step = 8;
    let brx = r.max.x - rad;
    let bry = r.max.y - rad;
    for i in 0..=step {
        let a = i as f32 / step as f32 * std::f32::consts::FRAC_PI_2;
        push(&mut pts, brx + rad * a.cos(), bry + rad * a.sin());
    }
    let blx = r.min.x + rad;
    for i in 0..=step {
        let a = std::f32::consts::FRAC_PI_2 + i as f32 / step as f32 * std::f32::consts::FRAC_PI_2;
        push(&mut pts, blx + rad * a.cos(), bry + rad * a.sin());
    }
    painter.add(egui::Shape::convex_polygon(
        pts.clone(),
        Color32::from_rgb(70, 130, 181),
        egui::Stroke::NONE,
    ));
    let stroke = egui::Stroke::new((1.2 * view.scale).max(1.0), Color32::from_rgb(53, 94, 124));
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        painter.line_segment([a, b], stroke);
    }
    // Inset top highlight: `inset 0 2px 0 rgba(255,255,255,.5)`.
    let hl = gfx::vrect(r.min.x + 2.0, r.min.y + 2.0, r.width() - 4.0, 1.4);
    gfx::rounded_rect(
        painter,
        view,
        hl.min.x,
        hl.min.y,
        hl.width(),
        hl.height(),
        0.7,
        Color32::from_rgba_unmultiplied(255, 255, 255, 125),
        None,
    );
}

fn text_size_item_rect(panel_x: f32, row_y: f32, index: usize) -> Rect {
    let mut cursor = panel_x + 16.0;
    for (i, size) in TEXT_SIZE_DISPLAY.iter().enumerate() {
        let w = (size * 0.72).max(10.0);
        let rect = gfx::vrect(cursor, row_y + 4.0, w, 72.0);
        if i == index {
            return rect;
        }
        cursor += w + 24.0;
    }
    gfx::vrect(cursor, row_y + 4.0, 20.0, 72.0)
}

fn draw_text_splash(painter: &Painter, view: View, env: &mut UiEnv, cell: Rect, hex: &str) {
    let key = format!("text_splash:{}", hex);
    if env.tex.get_existing(&key).is_none() {
        let path = env.assets.join("assets/paint/splash.svg");
        if let Ok(src) = std::fs::read_to_string(&path) {
            let data = src.replace("#662D91", hex);
            let _ = env
                .tex
                .get_bytes(env.ctx, &key, "splash.svg", data.as_bytes(), 2.0);
        }
    }
    let r = gfx::vrect(cell.min.x - 1.0, cell.min.y, 50.0, 54.0);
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

enum ConfirmResult {
    Pending,
    Yes,
    Cancel,
}

fn confirm_window(
    painter: &Painter,
    view: View,
    input: &FrameInput,
    cf: &ConfirmState,
) -> ConfirmResult {
    match confirm_modal(painter, view, input, &cf.title, &cf.message, "Delete", true) {
        ModalDecision::Pending => ConfirmResult::Pending,
        ModalDecision::Confirm => ConfirmResult::Yes,
        ModalDecision::Cancel => ConfirmResult::Cancel,
    }
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

// ---------------------------------------------------------------------------
// Original SVG watermark conversion (`SVGTools.getWatermark`)
// ---------------------------------------------------------------------------

fn watermark_svg(src: &str, color: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while let Some(rel) = src[i..].find('<') {
        let start = i + rel;
        out.push_str(&src[i..start]);
        if src[start..].starts_with("<!--") {
            if let Some(e) = src[start..].find("-->") {
                let end = start + e + 3;
                out.push_str(&src[start..end]);
                i = end;
                continue;
            }
        }
        if src[start..].starts_with("<?") || src[start..].starts_with("<!") {
            if let Some(e) = src[start..].find('>') {
                let end = start + e + 1;
                out.push_str(&src[start..end]);
                i = end;
                continue;
            }
        }
        let mut end = start + 1;
        let mut quote: Option<u8> = None;
        let bytes = src.as_bytes();
        while end < bytes.len() {
            let b = bytes[end];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            end += 1;
        }
        if end >= bytes.len() {
            out.push_str(&src[start..]);
            i = src.len();
            break;
        }
        let raw = &src[start + 1..end];
        let trimmed_start = raw.trim_start();
        let is_closing = trimmed_start.starts_with('/');
        let self_close = raw.trim_end().ends_with('/');
        let body = raw.trim().trim_end_matches('/').trim_end();
        let tag_len = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let tag = &body[..tag_len];
        let ltag = tag.to_ascii_lowercase();
        if ltag == "clippath" && !is_closing {
            // Remove the entire clipPath element.
            if let Some(close) = src[end + 1..].find("</clipPath>") {
                i = end + 1 + close + "</clipPath>".len();
                continue;
            }
        }
        if !is_closing && ltag == "image" {
            i = end + 1;
            continue;
        }
        let drawable = matches!(
            ltag.as_str(),
            "path"
                | "circle"
                | "ellipse"
                | "rect"
                | "polygon"
                | "polyline"
                | "line"
                | "text"
                | "use"
                | "tspan"
        );
        if drawable && !is_closing {
            let attr_src = &body[tag_len..];
            let rewritten = watermark_attrs(attr_src, color);
            out.push('<');
            out.push_str(tag);
            out.push_str(&rewritten);
            if self_close {
                out.push_str(" /");
            }
            out.push('>');
        } else {
            out.push_str(&src[start..=end]);
        }
        i = end + 1;
    }
    if i < src.len() {
        out.push_str(&src[i..]);
    }
    out
}

fn watermark_attrs(src: &str, color: &str) -> String {
    let attrs = parse_svg_attrs(src);
    let mut id = String::new();
    let mut fill: Option<String> = None;
    let mut stroke: Option<String> = None;
    let mut stroke_width: Option<String> = None;
    let mut kept: Vec<(String, String)> = Vec::new();
    for (name, value) in attrs {
        let lname = name.to_ascii_lowercase();
        match lname.as_str() {
            "id" => {
                id = value.to_ascii_lowercase();
                kept.push((name, value));
            }
            "fill" => fill = Some(value),
            "stroke" => stroke = Some(value),
            "stroke-width" => stroke_width = Some(value),
            "stroke-miterlimit" | "stroke-linecap" | "stroke-linejoin" | "style" => {
                if lname == "style" {
                    for part in value.split(';') {
                        let mut kv = part.splitn(2, ':');
                        if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
                            match k.trim().to_ascii_lowercase().as_str() {
                                "fill" => fill = Some(v.trim().to_string()),
                                "stroke" => stroke = Some(v.trim().to_string()),
                                "stroke-width" => stroke_width = Some(v.trim().to_string()),
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => kept.push((name, value)),
        }
    }
    let fill_l = fill.as_ref().map(|v| v.trim().to_ascii_lowercase());
    let fill_with_color = match fill_l.as_deref() {
        None => true,
        Some("none") => false,
        Some(v) => {
            if id.contains("border") {
                true
            } else if id.contains("skip") || id.contains("draw") {
                false
            } else if v == "#080808" || v == "#000000" || v.starts_with("rgba(0,0,0,0") {
                true
            } else if let Some((sat, bright)) = svg_color_hsb(v) {
                bright < 0.25 || ((0.5 - sat).powi(2) + (0.5 - bright).powi(2)).sqrt() < 0.25
            } else {
                false
            }
        }
    };
    let new_fill = if fill_l.as_deref() == Some("none") {
        "none"
    } else if fill_with_color {
        color
    } else {
        "white"
    };
    let stroke_on = stroke.is_some() || id.contains("draw");
    let new_stroke = if stroke_on { color } else { "none" };
    let sw = stroke_width.unwrap_or_else(|| "2".to_string());
    let mut out = String::new();
    for (name, value) in kept {
        out.push(' ');
        out.push_str(&name);
        out.push_str("=\"");
        out.push_str(&value.replace('"', "&quot;"));
        out.push('"');
    }
    out.push_str(&format!(
        " fill=\"{new_fill}\" stroke=\"{new_stroke}\" stroke-width=\"{sw}\" stroke-miterlimit=\"4\" stroke-linecap=\"round\" stroke-linejoin=\"round\""
    ));
    out
}

fn parse_svg_attrs(src: &str) -> Vec<(String, String)> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let ns = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == ns {
            i += 1;
            continue;
        }
        let name = src[ns..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                value = src[vs..i].to_string();
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = src[vs..i].to_string();
            }
        }
        out.push((name, value));
    }
    out
}

fn svg_color_hsb(v: &str) -> Option<(f32, f32)> {
    let (r, g, b) = if let Some(hex) = v.strip_prefix('#') {
        let h: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        let parse = |s: &str| u8::from_str_radix(s, 16).ok().map(|x| x as f32 / 255.0);
        match h.len() {
            6 => (parse(&h[0..2])?, parse(&h[2..4])?, parse(&h[4..6])?),
            3 => (parse(&h[0..1])?, parse(&h[1..2])?, parse(&h[2..3])?),
            _ => return None,
        }
    } else if v.starts_with("rgb") {
        let inner = v
            .trim_start_matches("rgba")
            .trim_start_matches("rgb")
            .trim_matches(|c| c == '(' || c == ')' || c == ' ');
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() < 3 {
            return None;
        }
        let p = |s: &str| {
            s.trim()
                .parse::<f32>()
                .ok()
                .map(|x| (x / 255.0).clamp(0.0, 1.0))
        };
        (p(parts[0])?, p(parts[1])?, p(parts[2])?)
    } else {
        match v {
            "black" => (0.0, 0.0, 0.0),
            "white" => (1.0, 1.0, 1.0),
            _ => return None,
        }
    };
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let bright = max;
    let sat = if max <= 0.0 { 0.0 } else { (max - min) / max };
    Some((sat, bright))
}
