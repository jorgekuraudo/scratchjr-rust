//! ScratchJr execution engine.
//!
//! The behavioural reference is `src/editor/engine/{Runtime,Thread,Prims}.js`.
//! The engine is intentionally independent from any UI framework: callers drive
//! it with [`Runtime::tick`] at the original 32 ms cadence (or accumulate real
//! time in [`Runtime::update`]) and observe the mutated [`crate::model::Project`].

use crate::blocks::{Arg, Block, BlockKind, HOP_LIST};
use crate::model::{Project, Sprite, GRID_SIZE, STAGE_HEIGHT, STAGE_WIDTH, STATUS_BAR_HEIGHT};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Original `window.setInterval(..., 32)`.
pub const TICK_SECONDS: f32 = 0.032;

// ---------------------------------------------------------------------------
// Audio abstraction
// ---------------------------------------------------------------------------

/// Minimal interface the runtime needs from an audio implementation.
/// The desktop app wires this to `rodio`; unit tests use [`SilentAudio`].
pub trait AudioBackend {
    /// Start playing `key` (a sound file name or library key).  `None` means
    /// the sound is unavailable, in which case ScratchJr advances immediately.
    fn play(&mut self, key: &str) -> Option<u64>;
    fn is_done(&mut self, handle: u64) -> bool;
    fn stop(&mut self, handle: u64);
    /// Called once per 32 ms engine tick.
    fn tick(&mut self) {}
}

/// Deterministic audio backend used by headless tests.
#[derive(Default)]
pub struct SilentAudio {
    next: u64,
    /// handle -> remaining ticks
    pub active: BTreeMap<u64, i32>,
    pub played: Vec<String>,
    pub stopped: Vec<u64>,
    /// Number of engine ticks a sound remains active. 0 means done on the same
    /// tick (still reported as playing until checked).
    pub duration_ticks: i32,
}

impl SilentAudio {
    /// Create a silent backend whose sounds last for `duration_ticks` ticks.
    pub fn with_duration(duration_ticks: i32) -> Self {
        Self {
            duration_ticks,
            ..Self::default()
        }
    }
}

impl AudioBackend for SilentAudio {
    fn play(&mut self, key: &str) -> Option<u64> {
        self.next += 1;
        let h = self.next;
        self.played.push(key.to_string());
        self.active.insert(h, self.duration_ticks);
        Some(h)
    }

    fn is_done(&mut self, handle: u64) -> bool {
        self.active.get(&handle).map(|r| *r <= 0).unwrap_or(true)
    }

    fn stop(&mut self, handle: u64) {
        self.stopped.push(handle);
        self.active.remove(&handle);
    }

    fn tick(&mut self) {
        for remaining in self.active.values_mut() {
            *remaining -= 1;
        }
        self.active.retain(|_, r| *r > 0);
    }
}

// ---------------------------------------------------------------------------
// Bytecode
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Instr {
    /// Start hat block (`onflag`, `onclick`, `ontouch`, `onmessage`).
    Start { kind: BlockKind, path: Vec<usize> },
    /// Regular command block.
    Prim {
        kind: BlockKind,
        arg: Arg,
        path: Vec<usize>,
    },
    /// Entry of a `repeat` C-block.  The repeat counter is keyed by this
    /// instruction's index inside the thread.
    RepeatCheck {
        arg: Arg,
        inside: usize,
        end: usize,
        path: Vec<usize>,
    },
    /// Unconditional jump back to a repeat check.
    RepeatJump { check: usize, path: Vec<usize> },
    /// `forever` end cap: jumps back to the start of the whole script.
    ForeverJump { target: usize, path: Vec<usize> },
}

impl Instr {
    pub fn block_kind(&self) -> BlockKind {
        match self {
            Instr::Start { kind, .. } => *kind,
            Instr::Prim { kind, .. } => *kind,
            Instr::RepeatCheck { .. } | Instr::RepeatJump { .. } => BlockKind::Repeat,
            Instr::ForeverJump { .. } => BlockKind::Forever,
        }
    }

    pub fn path(&self) -> &[usize] {
        match self {
            Instr::Start { path, .. }
            | Instr::Prim { path, .. }
            | Instr::RepeatCheck { path, .. }
            | Instr::RepeatJump { path, .. }
            | Instr::ForeverJump { path, .. } => path,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CompiledScript {
    pub code: Vec<Instr>,
    pub first_kind: Option<BlockKind>,
}

fn emit_seq(
    blocks: &[Block],
    prefix: &mut Vec<usize>,
    code: &mut Vec<Instr>,
    forever_target: usize,
) {
    for (i, b) in blocks.iter().enumerate() {
        prefix.push(i);
        match b.kind {
            BlockKind::Repeat => {
                let check = code.len();
                code.push(Instr::RepeatCheck {
                    arg: b.arg.clone(),
                    inside: check + 1,
                    end: 0, // patched below
                    path: prefix.clone(),
                });
                emit_seq(&b.inside, prefix, code, forever_target);
                code.push(Instr::RepeatJump {
                    check,
                    path: prefix.clone(),
                });
                let end = code.len();
                if let Instr::RepeatCheck { end: e, .. } = &mut code[check] {
                    *e = end;
                }
            }
            BlockKind::Forever => {
                code.push(Instr::ForeverJump {
                    target: forever_target,
                    path: prefix.clone(),
                });
            }
            k if k.is_start() => {
                code.push(Instr::Start {
                    kind: k,
                    path: prefix.clone(),
                });
            }
            k => {
                code.push(Instr::Prim {
                    kind: k,
                    arg: b.arg.clone(),
                    path: prefix.clone(),
                });
            }
        }
        prefix.pop();
    }
}

/// Compile one top-level strip.  The original interpreter walks linked block
/// objects directly; compiling to a tiny jump program gives the same order and
/// timing while making thread state easy to copy/cancel independently of the UI.
pub(crate) fn compile_script(script: &[Block]) -> CompiledScript {
    let first_kind = script.first().map(|b| b.kind);
    let forever_target = match first_kind {
        Some(k) if k.is_start() => 1,
        _ => 0,
    };
    let mut code = Vec::new();
    emit_seq(script, &mut Vec::new(), &mut code, forever_target);
    CompiledScript { code, first_kind }
}

// ---------------------------------------------------------------------------
// Thread
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Thread {
    pub id: u64,
    pub sprite_id: String,
    pub script_idx: usize,
    pub is_running: bool,
    pub(crate) code: Vec<Instr>,
    pub(crate) ip: usize,
    pub(crate) wait_timer: i32,
    pub(crate) count: i32,
    pub(crate) distance: f32,
    /// Base direction vector used by movement primitives: (2,0), (-2,0), ...
    pub(crate) vector: (f32, f32),
    pub(crate) angle_step: f32,
    pub(crate) final_angle: f32,
    pub(crate) repeat_counts: HashMap<usize, i32>,
    pub(crate) first_time: bool,
    pub(crate) called: Vec<u64>,
    pub(crate) audio_handle: Option<u64>,
    pub(crate) first_is_start: bool,
    pub(crate) first_is_ontouch: bool,
}

impl Thread {
    fn placeholder() -> Self {
        Self {
            id: 0,
            sprite_id: String::new(),
            script_idx: 0,
            is_running: false,
            code: Vec::new(),
            ip: 0,
            wait_timer: 0,
            count: -1,
            distance: -1.0,
            vector: (0.0, 0.0),
            angle_step: 0.0,
            final_angle: 0.0,
            repeat_counts: HashMap::new(),
            first_time: true,
            called: Vec::new(),
            audio_handle: None,
            first_is_start: false,
            first_is_ontouch: false,
        }
    }

    fn new(id: u64, sprite_id: String, script_idx: usize, compiled: CompiledScript) -> Self {
        let first_kind = compiled.first_kind;
        let first_is_start = first_kind.map(BlockKind::is_start).unwrap_or(false);
        let first_is_ontouch = first_kind == Some(BlockKind::OnTouch);
        Self {
            id,
            sprite_id,
            script_idx,
            is_running: true,
            code: compiled.code,
            ip: 0,
            wait_timer: 0,
            count: -1,
            distance: -1.0,
            vector: (0.0, 0.0),
            angle_step: 0.0,
            final_angle: 0.0,
            repeat_counts: HashMap::new(),
            first_time: true,
            called: Vec::new(),
            audio_handle: None,
            first_is_start,
            first_is_ontouch,
        }
    }

    fn clear_state(&mut self) {
        self.repeat_counts.clear();
        self.first_time = true;
        self.count = -1;
        self.wait_timer = 0;
        self.vector = (0.0, 0.0);
        self.distance = -1.0;
        self.called.clear();
        self.ip = 0;
        self.audio_handle = None;
    }

    pub(crate) fn current_kind(&self) -> Option<BlockKind> {
        self.code.get(self.ip).map(Instr::block_kind)
    }

    /// Currently highlighted block path, or `None`.  The original deliberately
    /// skips highlighting `repeat` and `gotopage`.
    pub fn active_path(&self) -> Option<&[usize]> {
        if !self.is_running {
            return None;
        }
        let instr = self.code.get(self.ip)?;
        let kind = instr.block_kind();
        if kind == BlockKind::Repeat || kind == BlockKind::GotoPage {
            return None;
        }
        Some(instr.path())
    }
}

// ---------------------------------------------------------------------------
// Runtime
// ---------------------------------------------------------------------------

/// Raster alpha mask for a sprite's artwork at its logical `w × h` dimensions.
#[derive(Clone, Debug)]
pub struct AlphaMask {
    pub width: u32,
    pub height: u32,
    /// Row-major alpha bytes (0..=255), top-left origin.
    pub alpha: Vec<u8>,
}

/// Supplies sprite artwork alpha masks to the runtime for exact `ontouch`
/// collision tests.  The desktop app backs this with rasterised bundled/project
/// assets; headless tests can supply fixed masks or omit it (falling back to
/// oriented bounding boxes).
pub trait AlphaMaskProvider {
    fn mask(&mut self, project: &Project, sprite: &Sprite) -> Option<Arc<AlphaMask>>;
}

pub struct Runtime {
    pub threads: Vec<Thread>,
    pub audio: Box<dyn AudioBackend>,
    next_thread_id: u64,
    generation: u64,
    mask_provider: Option<Box<dyn AlphaMaskProvider>>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    pub fn new() -> Self {
        Self::with_audio(Box::<SilentAudio>::default())
    }

    pub fn with_audio(audio: Box<dyn AudioBackend>) -> Self {
        Self {
            threads: Vec::new(),
            audio,
            next_thread_id: 0,
            generation: 0,
            mask_provider: None,
        }
    }

    /// Install a provider that rasterises sprite artwork into alpha masks for
    /// pixel-accurate `ontouch` collision tests.
    pub fn set_mask_provider(&mut self, provider: Box<dyn AlphaMaskProvider>) {
        self.mask_provider = Some(provider);
    }

    /// True when no non-touch script is active, mirroring `Runtime.inactive`.
    pub fn inactive(&self) -> bool {
        for t in &self.threads {
            if !t.is_running {
                continue;
            }
            if t.first_is_ontouch {
                if t.current_kind() != Some(BlockKind::OnTouch) {
                    return false;
                }
            } else {
                return false;
            }
        }
        true
    }

    pub fn has_active_threads(&self) -> bool {
        self.threads.iter().any(|t| t.is_running)
    }

    /// Highlighted block paths for `sprite_id` as `(script_idx, path)`.
    pub fn active_paths(&self, sprite_id: &str) -> Vec<(usize, Vec<usize>)> {
        self.threads
            .iter()
            .filter(|t| t.is_running && t.sprite_id == sprite_id)
            .filter_map(|t| t.active_path().map(|p| (t.script_idx, p.to_vec())))
            .collect()
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_thread_id += 1;
        self.next_thread_id
    }

    fn cleanup_dead(&mut self) {
        self.threads.retain(|t| t.is_running);
    }

    // ---- public control surface -----------------------------------------

    /// Green-flag button: stop everything, reset current page, start `onflag`
    /// and `ontouch` scripts across the page (`ScratchJr.runStrips`).
    pub fn run_green_flag(&mut self, project: &mut Project) {
        self.stop_all(project);
        self.reset_sprites(project);
        self.start_current_page_strips(project, &[BlockKind::OnFlag, BlockKind::OnTouch]);
    }

    /// Stop every thread, finalising partially executed primitives exactly like
    /// `Thread.stop(false)`.
    pub fn stop_all(&mut self, project: &mut Project) {
        let ids: Vec<u64> = self
            .threads
            .iter()
            .filter(|t| t.is_running)
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.stop_thread_by_id(project, id, false);
        }
        self.threads.clear();
    }

    /// Top-bar reset button: stop active non-touch work if needed, then send
    /// every sprite on the current page home.
    pub fn reset_all(&mut self, project: &mut Project) {
        if !self.inactive() {
            self.stop_all(project);
        }
        self.reset_sprites(project);
    }

    pub fn reset_sprites(&mut self, project: &mut Project) {
        let page = project.data.page_mut();
        for spr in &mut page.sprites {
            spr.go_home();
        }
    }

    /// Temporarily detach a sprite's running threads while it is dragged
    /// (official `runtime.removeRunScript(spr)` + re-concatenation on drop).
    pub fn take_sprite_threads(&mut self, sprite_id: &str) -> Vec<Thread> {
        let mut taken = Vec::new();
        let mut keep = Vec::with_capacity(self.threads.len());
        for t in self.threads.drain(..) {
            if t.sprite_id == sprite_id && t.is_running {
                taken.push(t);
            } else {
                keep.push(t);
            }
        }
        self.threads = keep;
        taken
    }

    /// Reattach threads previously detached by `take_sprite_threads`.
    pub fn restore_threads(&mut self, threads: Vec<Thread>) {
        self.threads.extend(threads);
    }

    /// Stop and remove every thread belonging to one sprite.
    pub fn stop_sprite_threads(&mut self, project: &mut Project, sprite_id: &str) {
        let ids: Vec<u64> = self
            .threads
            .iter()
            .filter(|t| t.is_running && t.sprite_id == sprite_id)
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.stop_thread_by_id(project, id, false);
        }
        self.threads.retain(|t| t.sprite_id != sprite_id);
    }

    /// A sprite was tapped on stage: trigger its `onclick` scripts and make
    /// sure every sprite has an active `ontouch` monitor.
    pub fn sprite_clicked(&mut self, project: &mut Project, sprite_id: &str) {
        self.start_scripts_for_sprite(project, sprite_id, &[BlockKind::OnClick]);
        self.start_current_page_strips(project, &[BlockKind::OnTouch]);
    }

    /// Manually trigger `onclick` for a sprite without launching touch
    /// monitors (useful from tests).
    pub fn trigger_click(&mut self, project: &mut Project, sprite_id: &str) {
        self.start_scripts_for_sprite(project, sprite_id, &[BlockKind::OnClick]);
    }

    /// Make sure every sprite with an `ontouch` script has its monitor thread.
    pub fn ensure_touch_monitors(&mut self, project: &mut Project) {
        self.start_current_page_strips(project, &[BlockKind::OnTouch]);
    }

    /// `stage.loadPageThreads`: reset sprites and start `onflag` + `ontouch`.
    pub fn load_page_threads(&mut self, project: &mut Project) {
        self.reset_sprites(project);
        self.start_current_page_strips(project, &[BlockKind::OnFlag, BlockKind::OnTouch]);
    }

    /// `stage.gotoPage(n)` with a 1-based page number.  Stops all scripts,
    /// switches page, sends the new page's sprites home and starts its `onflag`
    /// and `ontouch` scripts.
    pub fn goto_page(&mut self, project: &mut Project, page_number: usize) -> bool {
        if page_number < 1 || page_number > project.data.pages.len() {
            return false;
        }
        self.stop_all(project);
        project.data.switch_page(page_number - 1);
        self.load_page_threads(project);
        true
    }

    /// Go to the next page if there is one.
    pub fn next_page(&mut self, project: &mut Project) -> bool {
        let cur = project.data.current_page_index();
        if cur + 1 >= project.data.pages.len() {
            return false;
        }
        self.goto_page(project, cur + 2)
    }

    pub fn set_sprite_pos(&mut self, project: &mut Project, sprite_id: &str, x: f32, y: f32) {
        if let Some(spr) = project.data.page_mut().sprite_mut(sprite_id) {
            spr.x = x;
            spr.y = y;
            spr.wrap();
        }
    }

    /// Advance simulation by an accumulated real-time delta, ticking in 32 ms
    /// steps just like the original interval timer.
    pub fn update(&mut self, project: &mut Project, accumulator: &mut f32, dt: f32) {
        *accumulator += dt;
        // Avoid unbounded catch-up after a window stall.
        if *accumulator > 0.5 {
            *accumulator = 0.5;
        }
        while *accumulator >= TICK_SECONDS {
            *accumulator -= TICK_SECONDS;
            self.tick(project);
        }
    }

    /// One 32 ms engine tick.
    pub fn tick(&mut self, project: &mut Project) {
        self.cleanup_dead();
        if self.threads.is_empty() {
            self.audio.tick();
            return;
        }
        let mut i = 0usize;
        while i < self.threads.len() {
            if !self.threads[i].is_running {
                i += 1;
                continue;
            }
            let generation = self.generation;
            let mut t = std::mem::replace(&mut self.threads[i], Thread::placeholder());
            self.step_thread(&mut t, project);
            if generation == self.generation {
                if i < self.threads.len() {
                    self.threads[i] = t;
                } else {
                    self.threads.push(t);
                }
            }
            i += 1;
        }
        self.audio.tick();
    }

    // ---- starting scripts -------------------------------------------------

    fn start_current_page_strips(&mut self, project: &mut Project, kinds: &[BlockKind]) {
        let page = project.data.page();
        let mut tasks: Vec<(String, usize)> = Vec::new();
        for spr in &page.sprites {
            for (si, strip) in spr.scripts.iter().enumerate() {
                if let Some(first) = strip.first() {
                    if kinds.contains(&first.kind) {
                        tasks.push((spr.id.clone(), si));
                    }
                }
            }
        }
        let mut spawned = Vec::new();
        for (sid, si) in tasks {
            spawned.push(self.restart_script(project, &sid, si, true));
        }
        let _ = spawned;
    }

    fn start_scripts_for_sprite(
        &mut self,
        project: &mut Project,
        sprite_id: &str,
        kinds: &[BlockKind],
    ) {
        let page = project.data.page();
        let Some(spr) = page.sprite(sprite_id) else {
            return;
        };
        let indices: Vec<usize> = spr
            .scripts
            .iter()
            .enumerate()
            .filter(|(_, strip)| {
                strip
                    .first()
                    .map(|b| kinds.contains(&b.kind))
                    .unwrap_or(false)
            })
            .map(|(i, _)| i)
            .collect();
        for si in indices {
            self.restart_script(project, sprite_id, si, true);
        }
    }

    /// Start or restart the thread for the top-level script `(sprite, script_idx)`.
    /// Returns the thread id.  `ontouch` monitors are never interrupted or
    /// duplicated, matching `Runtime.restartThread`.
    pub fn restart_script(
        &mut self,
        project: &Project,
        sprite_id: &str,
        script_idx: usize,
        active_restart: bool,
    ) -> u64 {
        let Some(script) = project
            .data
            .page()
            .sprite(sprite_id)
            .and_then(|s| s.scripts.get(script_idx))
            .cloned()
        else {
            return 0;
        };
        let compiled = compile_script(&script);
        let first_kind = compiled.first_kind;
        if let Some(existing_idx) = self.threads.iter().position(|t| {
            t.sprite_id == sprite_id && t.script_idx == script_idx && t.first_kind() == first_kind
        }) {
            if first_kind == Some(BlockKind::OnTouch) {
                return self.threads[existing_idx].id;
            }
            let id = self.threads[existing_idx].id;
            // Stopping without touching the project is enough to override the
            // thread object with a fresh one below.
            self.threads[existing_idx] =
                Thread::new(id, sprite_id.to_string(), script_idx, compiled);
            return id;
        }
        let id = self.alloc_id();
        let thread = Thread::new(id, sprite_id.to_string(), script_idx, compiled);
        self.threads.push(thread);
        let _ = active_restart;
        id
    }

    // ---- stopping / finalisation -----------------------------------------

    fn stop_thread_by_id(&mut self, project: &mut Project, id: u64, stop_mine: bool) {
        let Some(idx) = self.threads.iter().position(|t| t.id == id) else {
            return;
        };
        let mut t = self.threads[idx].clone();
        self.stop_thread(&mut t, project, stop_mine);
        self.threads[idx] = t;
    }

    fn stop_thread(&mut self, t: &mut Thread, project: &mut Project, stop_mine: bool) {
        if !t.is_running {
            return;
        }
        self.end_prim(t, project, stop_mine);
        if let Some(h) = t.audio_handle.take() {
            self.audio.stop(h);
        }
        if let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) {
            spr.balloon = None;
        }
        t.clear_state();
        t.is_running = false;
    }

    /// `Thread.endPrim`: finish the currently executing block when a thread is
    /// interrupted.  `stop_mine` mirrors the original argument (true when the
    /// script was stopped by `stopmine`, which suppresses "commit" side effects).
    fn end_prim(&mut self, t: &Thread, project: &mut Project, stop_mine: bool) {
        let Some(instr) = t.code.get(t.ip) else {
            return;
        };
        let kind = instr.block_kind();
        let arg = match instr {
            Instr::Prim { arg, .. } => arg.clone(),
            Instr::RepeatCheck { arg, .. } => arg.clone(),
            _ => Arg::Null,
        };
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            return;
        };
        match kind {
            BlockKind::Down | BlockKind::Back | BlockKind::Forward | BlockKind::Up => {
                if t.distance > -1.0 && !stop_mine {
                    let factor = t.distance % 24.0;
                    let vx = t.vector.0 * factor;
                    let vy = t.vector.1 * factor;
                    spr.x += vx;
                    spr.y += vy;
                    spr.wrap();
                }
            }
            BlockKind::Hop => {
                let mut count = t.count;
                let n = arg.as_f32();
                count -= 1;
                if count > 0 {
                    let mut delta = 0.0f32;
                    let mut i = count;
                    while i > -1 {
                        if let Some(v) = HOP_LIST.get(count as usize) {
                            delta += *v;
                        }
                        i -= 1;
                    }
                    let dy = (spr.y - delta / 5.0 * n).clamp(0.0, STATUS_BAR_HEIGHT);
                    spr.x += 0.0;
                    spr.y = dy;
                }
            }
            BlockKind::PlaySnd | BlockKind::PlayUserSnd => {
                // Audio handles are stopped by `stop_thread`; kept here for
                // documentation parity with the original switch.
            }
            BlockKind::Hide => {
                spr.opacity = 0.0;
                if !t.first_is_start && !stop_mine {
                    spr.home_shown = false;
                }
            }
            BlockKind::Show => {
                spr.opacity = 1.0;
                if !t.first_is_start && !stop_mine {
                    spr.home_shown = true;
                }
            }
            BlockKind::Same => {
                let target = spr.default_scale;
                spr.set_scale_to(target);
            }
            BlockKind::Grow | BlockKind::Shrink => {
                if !t.first_is_start && !stop_mine {
                    spr.home_scale = spr.scale;
                }
            }
            BlockKind::Right | BlockKind::Left => {
                let mut angle = spr.angle;
                if (angle % 30.0).abs() > f32::EPSILON {
                    angle = ((angle / 30.0).floor() + 1.0) * 30.0;
                }
                spr.angle = angle % 360.0;
            }
            _ => {}
        }
    }

    // ---- interpreter ------------------------------------------------------

    fn step_thread(&mut self, t: &mut Thread, project: &mut Project) {
        loop {
            if !t.is_running {
                return;
            }
            if t.wait_timer > 0 {
                t.wait_timer -= 1;
                return;
            }
            if t.ip >= t.code.len() {
                if t.first_is_ontouch {
                    // Finished one bump-triggered body: return to the OnTouch
                    // monitor block and re-check next (same) tick.
                    t.ip = 0;
                    t.repeat_counts.clear();
                    continue;
                }
                t.is_running = false;
                if let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) {
                    spr.balloon = None;
                }
                return;
            }

            let instr = t.code[t.ip].clone();
            match instr {
                Instr::Start { kind, .. } => {
                    if kind == BlockKind::OnTouch {
                        // Prims.OnTouch: if touching another sprite, push the
                        // first block and fall into the body; otherwise wait a
                        // tick and stay on the monitor.
                        if self.sprite_touching_any(project, &t.sprite_id) {
                            t.ip += 1;
                            t.wait_timer = 1;
                        } else {
                            t.wait_timer = 1;
                        }
                    } else {
                        // Prims.Ignore for onflag/onclick/onmessage: advance
                        // immediately in the same tick.
                        t.ip += 1;
                    }
                }
                Instr::RepeatCheck {
                    arg, inside, end, ..
                } => {
                    let mut n = arg.as_f32();
                    if !n.is_finite() || n < 1.0 {
                        n = 1.0;
                    }
                    let counter = t.repeat_counts.entry(t.ip).or_insert(-1);
                    if *counter < 0 {
                        *counter = n as i32;
                    }
                    if *counter == 0 {
                        t.repeat_counts.remove(&t.ip);
                        t.ip = end;
                        t.wait_timer = 1;
                    } else {
                        *counter -= 1;
                        t.ip = inside;
                        // Yield once per iteration, as the original Repeat does.
                        return;
                    }
                }
                Instr::RepeatJump { check, .. } => {
                    t.ip = check;
                }
                Instr::ForeverJump { target, .. } => {
                    t.ip = target;
                    return;
                }
                Instr::Prim { kind, arg, .. } => {
                    if !self.run_prim(t, project, kind, &arg) {
                        return;
                    }
                }
            }
        }
    }

    /// Execute one command primitive.  Returns `false` if the interpreter loop
    /// should yield for this tick, `true` to continue with the next block now.
    fn run_prim(
        &mut self,
        t: &mut Thread,
        project: &mut Project,
        kind: BlockKind,
        arg: &Arg,
    ) -> bool {
        match kind {
            // Start hats are handled in step_thread; nested copies are ignored.
            BlockKind::OnFlag
            | BlockKind::OnClick
            | BlockKind::OnTouch
            | BlockKind::OnMessage
            | BlockKind::CaretCmd
            | BlockKind::CaretStart
            | BlockKind::CaretEnd
            | BlockKind::CaretRepeat => {
                t.ip += 1;
                true
            }
            BlockKind::EndStack => {
                t.wait_timer = 10;
                t.ip += 1;
                true
            }
            BlockKind::StopMine => {
                let current_id = t.id;
                let stop_ids: Vec<u64> = self
                    .threads
                    .iter()
                    .filter(|o| o.id != current_id && o.sprite_id == t.sprite_id && o.is_running)
                    .map(|o| o.id)
                    .collect();
                for id in stop_ids {
                    self.stop_thread_by_id(project, id, true);
                }
                t.ip += 1;
                false
            }
            BlockKind::Wait => {
                let n = arg.as_f32();
                let n = if n.is_finite() { n } else { 0.0 };
                t.wait_timer = (n * 3.125).round() as i32;
                t.ip += 1;
                true
            }
            BlockKind::Home => {
                if let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) {
                    spr.go_home();
                }
                t.wait_timer = 1;
                t.ip += 1;
                true
            }
            BlockKind::SetSpeed => {
                let num = arg.as_f32();
                let speed = 2f32.powf(num);
                if let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) {
                    spr.speed = speed;
                }
                t.wait_timer = 1;
                t.ip += 1;
                true
            }
            BlockKind::Forward | BlockKind::Back | BlockKind::Up | BlockKind::Down => {
                self.prim_move(t, project, kind, arg)
            }
            BlockKind::Hop => self.prim_hop(t, project, arg),
            BlockKind::Right | BlockKind::Left => self.prim_turn(t, project, kind, arg),
            BlockKind::Grow | BlockKind::Shrink => self.prim_scale(t, project, kind, arg),
            BlockKind::Same => self.prim_same(t, project),
            BlockKind::Show | BlockKind::Hide => self.prim_visibility(t, project, kind),
            BlockKind::Say => self.prim_say(t, project, arg),
            BlockKind::GotoPage => self.prim_goto_page(t, project, arg),
            BlockKind::Message => self.prim_message(t, project, arg),
            BlockKind::PlaySnd | BlockKind::PlayUserSnd => self.prim_play_sound(t, project, arg),
            _ => {
                // Unknown / legacy primitives behave like `Prims.Ignore`.
                t.ip += 1;
                true
            }
        }
    }

    fn speed_wait_factor(speed: f32) -> i32 {
        // Math.pow(2, 2 - Math.floor(speed / 2))
        let exp = 2.0 - (speed / 2.0).floor();
        2f32.powf(exp).round() as i32
    }

    fn prim_move(
        &mut self,
        t: &mut Thread,
        project: &mut Project,
        kind: BlockKind,
        arg: &Arg,
    ) -> bool {
        let arg_num = arg.as_f32();
        let num = if arg_num.is_finite() {
            arg_num * 24.0
        } else {
            0.0
        };
        let distance = num.abs();
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            t.ip += 1;
            return true;
        };
        let is_horizontal = matches!(kind, BlockKind::Forward | BlockKind::Back);
        if kind == BlockKind::Forward {
            spr.flip = false;
        } else if kind == BlockKind::Back {
            spr.flip = true;
        }
        let speed = spr.speed;

        if num == 0.0 {
            t.vector = (0.0, 0.0);
            t.distance = -1.0;
            t.ip += 1;
            t.wait_timer = match kind {
                BlockKind::Forward | BlockKind::Back => Self::speed_wait_factor(speed),
                _ => 1,
            };
            return true;
        }
        if t.distance < 0.0 {
            t.distance = distance;
            t.vector = match kind {
                BlockKind::Forward => (2.0, 0.0),
                BlockKind::Back => (-2.0, 0.0),
                BlockKind::Up => (0.0, -2.0),
                BlockKind::Down => (0.0, 2.0),
                _ => (0.0, 0.0),
            };
        }
        let half = arg_num * 12.0;
        let sign = if half == 0.0 { 1.0 } else { half.abs() / half };
        let step_x = t.vector.0 * speed * sign;
        let step_y = t.vector.1 * speed * sign;
        let step_len = (step_x * step_x + step_y * step_y).sqrt();
        let _ = is_horizontal;
        let remaining_after = t.distance - step_len;
        if remaining_after < 0.0 {
            // Original uses the old `strip.distance` with the unscaled base
            // vector for the final partial step.
            let vx = t.vector.0 * t.distance;
            let vy = t.vector.1 * t.distance;
            spr.x += vx;
            spr.y += vy;
            spr.wrap();
            t.distance = -1.0;
            t.vector = (0.0, 0.0);
            t.ip += 1;
        } else {
            spr.x += step_x;
            spr.y += step_y;
            spr.wrap();
            t.distance = remaining_after;
            t.wait_timer = 1;
        }
        true
    }

    fn prim_hop(&mut self, t: &mut Thread, project: &mut Project, arg: &Arg) -> bool {
        if t.count < 0 {
            t.count = HOP_LIST.len() as i32;
        }
        let n = arg.as_f32();
        let n = if n.is_finite() { n } else { 0.0 };
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            t.ip += 1;
            return true;
        };
        let mut count = t.count - 1;
        if count < 0 {
            t.count = -1;
            t.vector = (0.0, 0.0);
            t.ip += 1;
            return true;
        }
        let hop = HOP_LIST[count as usize];
        t.vector = (0.0, hop);
        let dy = (spr.y - hop / 5.0 * n).clamp(0.0, STATUS_BAR_HEIGHT);
        spr.x += 0.0;
        spr.y = dy;
        let exponent = 2.0 - (spr.speed / 2.0).floor();
        let extra = (2f32.powf(exponent) / 2.0).floor() as i32;
        t.wait_timer = 1 + extra;
        t.count = count;
        count = 0;
        let _ = count;
        true
    }

    fn prim_turn(
        &mut self,
        t: &mut Thread,
        project: &mut Project,
        kind: BlockKind,
        arg: &Arg,
    ) -> bool {
        let arg_num = arg.as_f32();
        let speed = project
            .data
            .page()
            .sprite(&t.sprite_id)
            .map(|s| s.speed)
            .unwrap_or(2.0);
        let sign = if kind == BlockKind::Right { 1.0 } else { -1.0 };
        if t.count < 0 {
            let num = arg_num * 30.0;
            let sgn = if num == 0.0 { 0.0 } else { num.abs() / num };
            t.count = (num.abs() / speed * 0.25).floor() as i32;
            t.angle_step = sign * speed * 4.0 * sgn;
            let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) else {
                t.ip += 1;
                return true;
            };
            let mut final_angle = spr.angle + sign * num;
            final_angle %= 360.0;
            if final_angle < 0.0 {
                final_angle += 360.0;
            }
            if final_angle > 360.0 {
                final_angle -= 360.0;
            }
            t.final_angle = final_angle;
        }
        let mut count = t.count - 1;
        if count < 0 {
            t.count = -1;
            if let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) {
                spr.angle = t.final_angle;
            }
            t.ip += 1;
        } else {
            if let Some(spr) = project.data.page_mut().sprite_mut(&t.sprite_id) {
                spr.angle += t.angle_step;
            }
            t.wait_timer = 1;
            t.count = count;
            count = 0;
            let _ = count;
        }
        true
    }

    fn prim_scale(
        &mut self,
        t: &mut Thread,
        project: &mut Project,
        kind: BlockKind,
        arg: &Arg,
    ) -> bool {
        let n = arg.as_f32();
        let n = if n.is_finite() { n } else { 0.0 };
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            t.ip += 1;
            return true;
        };
        let speed = spr.speed;
        let default_scale = spr.default_scale;
        let sign = if n == 0.0 { 0.0 } else { n.abs() / n };
        if t.count < 0 {
            let target = if kind == BlockKind::Grow {
                spr.scale + (10.0 * n * default_scale) / 100.0
            } else {
                spr.scale - (10.0 * n * default_scale) / 100.0
            };
            t.distance = (target * 1000.0).round() / 1000.0;
            t.count = (5.0 * n.abs() / speed).floor() as i32;
        }
        if t.count == 0 {
            t.count = -1;
            spr.set_scale_to(t.distance);
            if !t.first_is_start {
                spr.home_scale = spr.scale;
            }
            t.distance = -1.0;
            t.ip += 1;
            return true;
        }
        let delta = default_scale * 2.0 * speed * sign;
        if kind == BlockKind::Grow {
            spr.change_size_by(delta);
        } else {
            spr.change_size_by(-delta);
        }
        t.wait_timer = 1;
        t.count -= 1;
        true
    }

    fn prim_same(&mut self, t: &mut Thread, project: &mut Project) -> bool {
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            t.ip += 1;
            return true;
        };
        let speed = spr.speed;
        let default_scale = spr.default_scale;
        let n = (default_scale - spr.scale) / default_scale * 10.0;
        if n == 0.0 {
            t.wait_timer = 1;
            t.ip += 1;
            t.count = -1;
            t.distance = -1.0;
            if !t.first_is_start {
                spr.home_scale = default_scale;
            }
            return true;
        }
        if t.count < 0 {
            t.distance = default_scale * n.abs() / n * speed;
            t.count = (5.0 * n.abs().floor() / speed).floor() as i32;
            if !t.first_is_start {
                spr.home_scale = default_scale;
            }
        }
        if t.count == 0 {
            t.count = -1;
            spr.set_scale_to(default_scale);
            t.distance = -1.0;
            t.ip += 1;
            return true;
        }
        spr.change_size_by(t.distance * 2.0);
        t.wait_timer = 1;
        t.count -= 1;
        true
    }

    fn prim_visibility(&mut self, t: &mut Thread, project: &mut Project, kind: BlockKind) -> bool {
        let show = kind == BlockKind::Show;
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            t.ip += 1;
            return true;
        };
        spr.shown = show;
        let speed = spr.speed;
        if t.count < 0 {
            t.count = if speed == 4.0 {
                0
            } else {
                (15.0 / speed).floor() as i32
            };
        }
        if t.count == 0 {
            t.count = -1;
            spr.opacity = if show { 1.0 } else { 0.0 };
            t.ip += 1;
            if !t.first_is_start {
                spr.home_shown = show;
            }
            return true;
        }
        let step = speed / 15.0;
        if show {
            spr.opacity = (spr.opacity + step).min(1.0);
        } else {
            spr.opacity = (spr.opacity - step).max(0.0);
        }
        t.wait_timer = 2;
        t.count -= 1;
        true
    }

    fn prim_say(&mut self, t: &mut Thread, project: &mut Project, arg: &Arg) -> bool {
        let s = arg.as_string();
        let page = project.data.page_mut();
        let Some(spr) = page.sprite_mut(&t.sprite_id) else {
            t.ip += 1;
            return true;
        };
        if t.count < 0 {
            // 7-8 characters per second; at least 30 ticks.
            let len = s.chars().count() as f32;
            t.count = 30.max((len / 8.0).round() as i32 * 30);
            spr.balloon = Some(s);
            // The original does not wait here; the same tick immediately runs
            // Say again and starts counting down.
        } else {
            let count = t.count - 1;
            if count < 0 {
                t.count = -1;
                spr.balloon = None;
                t.ip += 1;
            } else {
                t.wait_timer = 1;
                t.count = count;
            }
        }
        true
    }

    fn prim_goto_page(&mut self, t: &mut Thread, project: &mut Project, arg: &Arg) -> bool {
        if t.count < 0 {
            t.count = 2; // delay for a tenth of a second (two ticks)
            return true;
        }
        let count = t.count - 1;
        if count < 0 {
            t.count = -1;
            let n = arg.as_f32();
            if n.is_finite() && n >= 1.0 && (n as usize) <= project.data.pages.len() {
                let n = n as usize;
                t.is_running = false;
                // Stop other threads before switching page; this thread is not
                // in `self.threads` while it is being stepped.
                self.goto_page(project, n);
                self.generation += 1;
            }
            // Invalid page numbers leave the block active, like the original
            // (gotoPage simply returns, the block is never advanced).
            return false;
        }
        t.wait_timer = 1;
        t.count = count;
        true
    }

    fn prim_message(&mut self, t: &mut Thread, project: &mut Project, arg: &Arg) -> bool {
        if t.first_time {
            let msg = arg.as_string();
            let mut receivers: Vec<(String, usize)> = Vec::new();
            {
                let page = project.data.page();
                for spr in &page.sprites {
                    for (si, strip) in spr.scripts.iter().enumerate() {
                        if let Some(first) = strip.first() {
                            if first.kind == BlockKind::OnMessage && first.arg.as_string() == msg {
                                receivers.push((spr.id.clone(), si));
                            }
                        }
                    }
                }
            }
            let mut called = Vec::new();
            for (sid, si) in receivers {
                let id = self.restart_script(project, &sid, si, true);
                if id != 0 {
                    called.push(id);
                }
            }
            t.first_time = false;
            t.called = called;
        }
        let done = t.called.iter().all(|id| {
            self.threads
                .iter()
                .find(|o| o.id == *id)
                .map(|o| !o.is_running)
                .unwrap_or(true)
        });
        if done {
            t.called.clear();
            t.first_time = true;
            t.ip += 1;
            t.wait_timer = 2;
            true
        } else {
            false
        }
    }

    fn prim_play_sound(&mut self, t: &mut Thread, project: &mut Project, arg: &Arg) -> bool {
        let key = project
            .data
            .page()
            .sprite(&t.sprite_id)
            .and_then(|s| s.sound_for_arg(arg));
        if t.audio_handle.is_none() {
            let Some(key) = key else {
                // No sound registered: advance without delay.
                t.ip += 1;
                return true;
            };
            match self.audio.play(&key) {
                Some(handle) => t.audio_handle = Some(handle),
                None => {
                    t.ip += 1;
                    return true;
                }
            }
        }
        let done = t
            .audio_handle
            .map(|h| self.audio.is_done(h))
            .unwrap_or(true);
        if done {
            t.audio_handle = None;
            t.ip += 1;
            t.wait_timer = 0;
        } else {
            t.wait_timer = 4;
        }
        true
    }

    // ---- touching sprites -------------------------------------------------

    /// `Sprite.touchingAny`: shown sprite vs any other shown sprite (text boxes
    /// excluded), using the original 1.5× effect-box prefilter and a pixel
    /// alpha-mask intersection when the app supplies artwork masks.  Without a
    /// mask provider (headless tests) it falls back to rotated rectangle SAT.
    fn sprite_touching_any(&mut self, project: &Project, sprite_id: &str) -> bool {
        let page = project.data.page();
        let Some(me) = page.sprite(sprite_id) else {
            return false;
        };
        if !me.shown || me.is_text() {
            return false;
        }
        let me = me.clone();
        let a = sprite_effect_box(&me);
        for other in &page.sprites {
            if other.id == me.id || other.is_text() || !other.shown {
                continue;
            }
            let b = sprite_effect_box(other);
            if !a.intersects(&b) {
                continue;
            }
            if let Some(provider) = self.mask_provider.as_mut() {
                let mask_a = provider.mask(project, &me);
                let mask_b = provider.mask(project, other);
                if let (Some(ma), Some(mb)) = (mask_a, mask_b) {
                    if alpha_masks_intersect(&me, other, &ma, &mb) {
                        return true;
                    }
                    continue;
                }
            }
            if oriented_boxes_intersect(&me, other) {
                return true;
            }
        }
        false
    }
}

impl Thread {
    fn first_kind(&self) -> Option<BlockKind> {
        self.code.first().map(Instr::block_kind)
    }
}

#[derive(Clone, Copy, Debug)]
struct Aabb {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Aabb {
    fn intersects(&self, o: &Aabb) -> bool {
        self.x < o.x + o.w && self.x + self.w > o.x && self.y < o.y + o.h && self.y + self.h > o.y
    }
}

fn sprite_effect_box(s: &Sprite) -> Aabb {
    let max = s.w.max(s.h);
    let w = (max * 1.5 * s.scale).floor().max(1.0);
    let h = w;
    Aabb {
        x: (s.x - w / 2.0).floor(),
        y: (s.y - h / 2.0).floor(),
        w,
        h,
    }
}

fn sprite_world_aabb(s: &Sprite) -> (f32, f32, f32, f32) {
    let hw = s.w * s.scale * 0.5;
    let hh = s.h * s.scale * 0.5;
    let rad = s.angle.to_radians();
    let (sin, cos) = rad.sin_cos();
    let flip = if s.flip { -1.0 } else { 1.0 };
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let lx = sx * hw * flip;
        let ly = sy * hh;
        let x = s.x + lx * cos - ly * sin;
        let y = s.y + lx * sin + ly * cos;
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    (min_x, min_y, max_x, max_y)
}

fn sample_mask_alpha(s: &Sprite, mask: &AlphaMask, wx: f32, wy: f32) -> u8 {
    let hw = s.w * s.scale * 0.5;
    let hh = s.h * s.scale * 0.5;
    if hw <= 0.0 || hh <= 0.0 || mask.width == 0 || mask.height == 0 {
        return 0;
    }
    let rad = s.angle.to_radians();
    let (sin, cos) = rad.sin_cos();
    let dx = wx - s.x;
    let dy = wy - s.y;
    let mut lx = dx * cos + dy * sin;
    let ly = -dx * sin + dy * cos;
    if s.flip {
        lx = -lx;
    }
    let u = lx / hw * 0.5 + 0.5;
    let v = ly / hh * 0.5 + 0.5;
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return 0;
    }
    let ix = ((u * mask.width as f32) as u32).min(mask.width - 1);
    let iy = ((v * mask.height as f32) as u32).min(mask.height - 1);
    mask.alpha[(iy * mask.width + ix) as usize]
}

/// Exact alpha-mask intersection used by the original `Sprite.verifyHit`:
/// scan the overlapping stage pixels and require both transformed sprites to
/// have non-zero alpha at the same pixel.
fn alpha_masks_intersect(a: &Sprite, b: &Sprite, ma: &AlphaMask, mb: &AlphaMask) -> bool {
    let (ax0, ay0, ax1, ay1) = sprite_world_aabb(a);
    let (bx0, by0, bx1, by1) = sprite_world_aabb(b);
    let x0 = ax0.max(bx0).floor().max(0.0) as i32;
    let y0 = ay0.max(by0).floor().max(0.0) as i32;
    let x1 = ax1.min(bx1).ceil().min(STAGE_WIDTH) as i32;
    let y1 = ay1.min(by1).ceil().min(STAGE_HEIGHT) as i32;
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let wx = x as f32 + 0.5;
            let wy = y as f32 + 0.5;
            if sample_mask_alpha(a, ma, wx, wy) > 8 && sample_mask_alpha(b, mb, wx, wy) > 8 {
                return true;
            }
        }
    }
    false
}

/// Separating-axis test on the sprites' rotated rectangles.  Used only when no
/// alpha-mask provider is installed (headless engine tests).
fn oriented_boxes_intersect(a: &Sprite, b: &Sprite) -> bool {
    let corners = |s: &Sprite| -> [(f32, f32); 4] {
        let hw = s.w * s.scale / 2.0;
        let hh = s.h * s.scale / 2.0;
        let rad = s.angle.to_radians();
        let (sin, cos) = rad.sin_cos();
        let flip = if s.flip { -1.0 } else { 1.0 };
        let mut pts = [(0.0, 0.0); 4];
        for (i, (sx, sy)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .enumerate()
        {
            let lx = sx * hw * flip;
            let ly = sy * hh;
            pts[i] = (s.x + lx * cos - ly * sin, s.y + lx * sin + ly * cos);
        }
        pts
    };
    let pa = corners(a);
    let pb = corners(b);
    let mut axes = Vec::with_capacity(4);
    for poly in [&pa, &pb] {
        for i in 0..2 {
            let dx = poly[i + 1].0 - poly[i].0;
            let dy = poly[i + 1].1 - poly[i].1;
            let len = (dx * dx + dy * dy).sqrt();
            if len > f32::EPSILON {
                axes.push((-dy / len, dx / len));
            }
        }
    }
    for (ax, ay) in axes {
        let project = |poly: &[(f32, f32); 4]| {
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            for (x, y) in poly {
                let p = x * ax + y * ay;
                min = min.min(p);
                max = max.max(p);
            }
            (min, max)
        };
        let (amin, amax) = project(&pa);
        let (bmin, bmax) = project(&pb);
        if amax < bmin || bmax < amin {
            return false;
        }
    }
    true
}

/// Compile a script for tests/tools.
pub fn script_instruction_count(script: &[Block]) -> usize {
    compile_script(script).code.len()
}

/// Resolve a page's sprites to their final positions after a number of ticks.
/// Convenience helper used by integration tests and docs examples.
pub fn run_ticks(runtime: &mut Runtime, project: &mut Project, ticks: usize) {
    for _ in 0..ticks {
        runtime.tick(project);
    }
}

/// Make sure unused constants remain part of the public documentation surface.
pub const STAGE_BOUNDS: (f32, f32) = (STAGE_WIDTH, STAGE_HEIGHT);
pub const GRID_CELL: f32 = GRID_SIZE;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BlockKind::*;
    use crate::blocks::Script;
    use crate::engine::Instr::*;

    fn script(blocks: Vec<Block>) -> Script {
        blocks
    }

    fn np(kind: BlockKind, n: f64) -> Block {
        Block::with_arg(kind, Arg::Num(n))
    }

    fn init_project(sid_out: &mut String) -> Project {
        let p = Project::new("Test");
        let id = p.page().sprites[0].id.clone();
        *sid_out = id;
        p
    }

    fn add_script(p: &mut Project, sid: &str, blocks: Vec<Block>) {
        p.page_mut()
            .sprite_mut(sid)
            .unwrap()
            .scripts
            .push(script(blocks));
    }

    #[test]
    fn compile_repeat_and_forever_targets() {
        let mut r = np(Repeat, 3.0);
        r.inside.push(np(Forward, 1.0));
        let c = compile_script(&[
            Block::with_arg(OnFlag, Arg::Null),
            r,
            Block::with_arg(Forever, Arg::Null),
        ]);
        assert_eq!(c.code[0].block_kind(), OnFlag);
        assert!(matches!(
            c.code[1],
            RepeatCheck {
                inside: 2,
                end: 4,
                ..
            }
        ));
        assert!(matches!(c.code[3], RepeatJump { check: 1, .. }));
        assert!(matches!(c.code[4], ForeverJump { target: 1, .. }));
    }

    #[test]
    fn forward_moves_with_original_step_count_and_wraps() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnFlag, Arg::Null), np(Forward, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        // Tick 0 runs onflag immediately and moves 4 px.
        rt.tick(&mut p);
        assert_eq!(p.page().sprite(&sid).unwrap().x, 244.0);
        for _ in 0..5 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
        // One more tick finishes the movement primitive (zero-length tail).
        rt.tick(&mut p);
        assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
        assert!(rt.threads.is_empty() || rt.threads.iter().all(|t| !t.is_running));
    }

    #[test]
    fn back_flips_sprite_and_moves_left() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnFlag, Arg::Null), np(Back, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        rt.tick(&mut p);
        let s = p.page().sprite(&sid).unwrap();
        assert!(s.flip);
        assert_eq!(s.x, 236.0);
        rt.stop_all(&mut p);
        // Stopping mid-move commits remaining distance via endPrim.
        assert!(p.page().sprite(&sid).unwrap().x < 236.0);
    }

    #[test]
    fn right_turns_30_degrees_in_four_ticks_at_speed_2() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnFlag, Arg::Null), np(Right, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        // count=3, each tick moves by 8 deg, fourth tick snaps to 30.
        rt.tick(&mut p);
        assert_eq!(p.page().sprite(&sid).unwrap().angle, 8.0);
        rt.tick(&mut p);
        assert_eq!(p.page().sprite(&sid).unwrap().angle, 16.0);
        rt.tick(&mut p);
        assert_eq!(p.page().sprite(&sid).unwrap().angle, 24.0);
        rt.tick(&mut p);
        assert_eq!(p.page().sprite(&sid).unwrap().angle, 30.0);
    }

    #[test]
    fn repeat_executes_body_n_times_then_continues() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        let mut rep = np(Repeat, 3.0);
        rep.inside.push(np(Forward, 1.0));
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnFlag, Arg::Null), rep, np(Up, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..40 {
            rt.tick(&mut p);
            if rt.inactive() {
                break;
            }
        }
        let s = p.page().sprite(&sid).unwrap();
        assert_eq!(s.x, 240.0 + 3.0 * 24.0);
        assert_eq!(s.y, 180.0 - 24.0);
        assert!(rt.inactive());
    }

    #[test]
    fn repeat_zero_is_treated_as_one() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        let mut rep = np(Repeat, 0.0);
        rep.inside.push(np(Forward, 1.0));
        add_script(&mut p, &sid, vec![Block::with_arg(OnFlag, Arg::Null), rep]);
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..20 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
    }

    #[test]
    fn forever_loops_until_stopped() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                np(Forward, 1.0),
                Block::with_arg(Forever, Arg::Null),
            ],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..50 {
            rt.tick(&mut p);
        }
        assert!(!rt.inactive());
        let x = p.page().sprite(&sid).unwrap().x;
        assert_ne!(x, 240.0);
        let before = x;
        for _ in 0..20 {
            rt.tick(&mut p);
        }
        assert_ne!(p.page().sprite(&sid).unwrap().x, before);
        rt.stop_all(&mut p);
        assert!(rt.inactive());
    }

    #[test]
    fn wait_and_say_timing_match_original_tick_counts() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                np(Wait, 10.0),
                Block::with_arg(Say, Arg::Str("hello".into())),
                np(Forward, 1.0),
            ],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        // First tick executes Wait (31 ticks waitTimer) and decrements once on
        // the next tick...
        rt.tick(&mut p);
        for _ in 0..31 {
            rt.tick(&mut p);
        }
        // Wait has now elapsed; Say opens on this tick or next depending on
        // countdown boundary.  Advance until balloon appears.
        let mut seen_balloon = false;
        for _ in 0..3 {
            rt.tick(&mut p);
            if p.page().sprite(&sid).unwrap().balloon.as_deref() == Some("hello") {
                seen_balloon = true;
                break;
            }
        }
        assert!(seen_balloon, "say balloon should stay open while timing");
        // 30 ticks minimum, then movement.  Balloon must eventually close.
        for _ in 0..120 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().balloon, None);
        assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
    }

    #[test]
    fn concurrent_scripts_both_run() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnFlag, Arg::Null), np(Forward, 1.0)],
        );
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnFlag, Arg::Null), np(Down, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..20 {
            rt.tick(&mut p);
        }
        let s = p.page().sprite(&sid).unwrap();
        assert_eq!((s.x, s.y), (264.0, 204.0));
    }

    #[test]
    fn stopmine_stops_other_scripts_of_same_sprite_only() {
        let mut a = String::new();
        let mut p = init_project(&mut a);
        let b = p
            .page_mut()
            .add_character("Purple.svg", "Tac", 161.0, 185.0);
        p.page_mut().sprite_mut(&a).unwrap().scripts.push(vec![
            Block::with_arg(OnFlag, Arg::Null),
            np(Forward, 10.0),
            Block::with_arg(StopMine, Arg::Null),
        ]);
        p.page_mut().sprite_mut(&a).unwrap().scripts.push(vec![
            Block::with_arg(OnFlag, Arg::Null),
            Block::with_arg(Hide, Arg::Null),
            np(Wait, 50.0),
        ]);
        add_script(
            &mut p,
            &b,
            vec![Block::with_arg(OnFlag, Arg::Null), np(Down, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..90 {
            rt.tick(&mut p);
        }
        // Thread of sprite A's second script must have been stopped.
        assert!(
            rt.threads
                .iter()
                .filter(|t| t.sprite_id == a && t.is_running)
                .count()
                <= 1
        );
        // B is unaffected.
        assert_eq!(p.page().sprite(&b).unwrap().y, 204.0);
    }

    #[test]
    fn grow_shrink_and_same_scale_behaviour() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                np(Grow, 2.0),
                Block::with_arg(Shrink, Arg::Num(2.0)),
                Block::with_arg(Same, Arg::Null),
            ],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..80 {
            rt.tick(&mut p);
            if rt.inactive() {
                break;
            }
        }
        let s = p.page().sprite(&sid).unwrap();
        assert!((s.scale - 0.5).abs() < 1e-4, "scale was {}", s.scale);
    }

    #[test]
    fn show_hide_fade_and_home_restore() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                Block::with_arg(Hide, Arg::Null),
            ],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        rt.tick(&mut p); // Hide sets shown=false immediately and fades
        assert!(!p.page().sprite(&sid).unwrap().shown);
        assert!(p.page().sprite(&sid).unwrap().opacity < 1.0);
        for _ in 0..20 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().opacity, 0.0);
        assert!(rt.inactive());
        // Green flag resets to home shown state.
        rt.run_green_flag(&mut p);
        rt.tick(&mut p);
        // Note: pressing green flag starts the script again, but go_home ran
        // before starting: opacity is restored to 1 then Hide fades one step.
        assert!(!p.page().sprite(&sid).unwrap().shown);
    }

    #[test]
    fn message_starts_matching_receivers_and_sender_waits() {
        let mut cat = String::new();
        let mut p = init_project(&mut cat);
        let dog = p.page_mut().add_character("Dog.svg", "Dog", 100.0, 100.0);
        add_script(
            &mut p,
            &dog,
            vec![
                Block::with_arg(OnMessage, Arg::Str("Orange".into())),
                np(Forward, 1.0),
            ],
        );
        add_script(
            &mut p,
            &cat,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                Block::with_arg(Message, Arg::Str("Orange".into())),
                np(Down, 1.0),
            ],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..25 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&dog).unwrap().x, 264.0);
        assert_eq!(p.page().sprite(&cat).unwrap().y, 204.0);
    }

    #[test]
    fn goto_page_switches_page_stops_scripts_and_autostarts_new_page() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        p.add_page_after_current();
        // page 2 starts with its own mascot. Add script on page 1 (first page)
        // goto page 2.
        let p1 = &mut p.data.pages[0];
        let s1 = p1.sprites[0].id.clone();
        p1.sprite_mut(&s1).unwrap().scripts.push(vec![
            Block::with_arg(OnFlag, Arg::Null),
            Block::with_arg(GotoPage, Arg::Str("2".into())),
        ]);
        let s2 = p.data.pages[1].sprites[0].id.clone();
        p.data.pages[1]
            .sprite_mut(&s2)
            .unwrap()
            .scripts
            .push(vec![Block::with_arg(OnFlag, Arg::Null), np(Forward, 1.0)]);
        assert_eq!(p.data.current_page, "page 2");
        p.data.switch_page(0);
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..15 {
            rt.tick(&mut p);
        }
        assert_eq!(p.data.current_page, "page 2");
        assert_eq!(p.page().sprites[0].id, s2);
        // onflag of new page auto-started: its mascot moved right.
        assert_eq!(p.page().sprite(&s2).unwrap().x, 264.0);
        let _ = sid;
    }

    #[test]
    fn play_sound_waits_until_audio_done() {
        let audio = SilentAudio {
            duration_ticks: 6,
            ..Default::default()
        };
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                Block::with_arg(PlaySnd, Arg::Str("pop.mp3".into())),
                np(Forward, 1.0),
            ],
        );
        let mut rt = Runtime::with_audio(Box::new(audio));
        rt.run_green_flag(&mut p);
        for _ in 0..4 {
            rt.tick(&mut p);
        }
        assert_eq!(
            p.page().sprite(&sid).unwrap().x,
            240.0,
            "must wait for sound"
        );
        for _ in 0..15 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
    }

    #[test]
    fn missing_sound_is_skipped_immediately() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                Block::with_arg(PlaySnd, Arg::Str("missing.mp3".into())),
                np(Forward, 1.0),
            ],
        );
        // Use a backend that rejects everything, unlike SilentAudio.
        struct Missing;
        impl AudioBackend for Missing {
            fn play(&mut self, _: &str) -> Option<u64> {
                None
            }
            fn is_done(&mut self, _: u64) -> bool {
                true
            }
            fn stop(&mut self, _: u64) {}
        }
        let mut rt = Runtime::with_audio(Box::new(Missing));
        rt.run_green_flag(&mut p);
        for _ in 0..15 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
    }

    #[test]
    fn ontouch_triggers_on_overlap_and_returns_to_monitor() {
        let mut a = String::new();
        let mut p = init_project(&mut a);
        let b = p.page_mut().add_character("Dog.svg", "Dog", 100.0, 100.0);
        // Put B on top of A.
        {
            let sb = p.page_mut().sprite_mut(&b).unwrap();
            sb.x = 240.0;
            sb.y = 180.0;
            sb.home_x = 240.0;
            sb.home_y = 180.0;
        }
        add_script(
            &mut p,
            &a,
            vec![Block::with_arg(OnTouch, Arg::Null), np(Forward, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        for _ in 0..20 {
            rt.tick(&mut p);
        }
        // Repeated triggers keep moving until no longer overlapping, so x must
        // have increased by more than one step.
        let ax = p.page().sprite(&a).unwrap().x;
        assert!(ax > 264.0, "x was {ax}");
        assert!(!rt.inactive() || rt.has_active_threads());
    }

    #[test]
    fn on_click_starts_script_without_touch_monitors() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![Block::with_arg(OnClick, Arg::Null), np(Up, 1.0)],
        );
        let mut rt = Runtime::new();
        rt.trigger_click(&mut p, &sid);
        for _ in 0..15 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().y, 156.0);
    }

    #[test]
    fn set_speed_and_hop_follow_original_timings() {
        let mut sid = String::new();
        let mut p = init_project(&mut sid);
        add_script(
            &mut p,
            &sid,
            vec![
                Block::with_arg(OnFlag, Arg::Null),
                Block::with_arg(SetSpeed, Arg::Num(2.0)),
                np(Hop, 2.0),
            ],
        );
        let mut rt = Runtime::new();
        rt.run_green_flag(&mut p);
        rt.tick(&mut p); // set speed = 4
        assert_eq!(p.page().sprite(&sid).unwrap().speed, 4.0);
        // Hop starts next tick; first hopList[10]=48 -> dy = 180 - 48/5*2 = 160.8
        rt.tick(&mut p);
        assert!((p.page().sprite(&sid).unwrap().y - 160.8).abs() < 1e-4);
        for _ in 0..30 {
            rt.tick(&mut p);
        }
        assert_eq!(p.page().sprite(&sid).unwrap().y, 180.0);
    }
    struct MapMasks(HashMap<String, Arc<AlphaMask>>);
    impl AlphaMaskProvider for MapMasks {
        fn mask(&mut self, _project: &Project, sprite: &Sprite) -> Option<Arc<AlphaMask>> {
            self.0.get(&sprite.id).cloned()
        }
    }

    fn half_mask(left: bool) -> Arc<AlphaMask> {
        let w = 64u32;
        let h = 64u32;
        let mut alpha = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let opaque = if left { x < w / 2 } else { x >= w / 2 };
                if opaque {
                    alpha[(y * w + x) as usize] = 255;
                }
            }
        }
        Arc::new(AlphaMask {
            width: w,
            height: h,
            alpha,
        })
    }

    #[test]
    fn ontouch_uses_pixel_alpha_masks_not_just_bounding_boxes() {
        let mut a = String::new();
        let mut p = init_project(&mut a);
        let b = p.page_mut().add_character("Dog.svg", "Dog", 100.0, 100.0);
        {
            let sa = p.page_mut().sprite_mut(&a).unwrap();
            sa.w = 100.0;
            sa.h = 100.0;
            sa.scale = 1.0;
            sa.x = 200.0;
            sa.y = 180.0;
            sa.home_x = 200.0;
            sa.home_y = 180.0;
            let sb = p.page_mut().sprite_mut(&b).unwrap();
            sb.w = 100.0;
            sb.h = 100.0;
            sb.scale = 1.0;
            sb.x = 230.0;
            sb.y = 180.0;
            sb.home_x = 230.0;
            sb.home_y = 180.0;
        }
        add_script(
            &mut p,
            &a,
            vec![Block::with_arg(OnTouch, Arg::Null), np(Forward, 1.0)],
        );
        let mut masks = HashMap::new();
        masks.insert(a.clone(), half_mask(true));
        masks.insert(b.clone(), half_mask(false));
        let mut rt = Runtime::new();
        rt.set_mask_provider(Box::new(MapMasks(masks)));
        rt.run_green_flag(&mut p);
        for _ in 0..10 {
            rt.tick(&mut p);
        }
        // Bounding boxes overlap, but the opaque halves do not touch.
        assert_eq!(p.page().sprite(&a).unwrap().x, 200.0);

        // Slide B left so the opaque halves overlap: ontouch must now fire.
        {
            let sb = p.page_mut().sprite_mut(&b).unwrap();
            sb.x = 180.0;
            sb.home_x = 180.0;
        }
        for _ in 0..12 {
            rt.tick(&mut p);
        }
        assert!(
            p.page().sprite(&a).unwrap().x > 200.0,
            "alpha-mask overlap should trigger ontouch"
        );
    }
}
