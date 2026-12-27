# Porting Plan and Status

The port follows the seven phases in the task brief.  Phases 1–7 are
substantially implemented; the remaining known gaps are tracked in
`docs/FEATURE_INVENTORY.md`.

## Phase 1 — Repository analysis (complete)

* Mapped the reference Electron app (`src/main.js`, `src/electronClient.js`)
  and the shared web application under `src/app/src`.
* Read block definitions (`BlockSpecs.js`), block/docking behaviour
  (`Block.js`, `BlockArg.js`), editor controller (`ScratchJr.js`), project and
  page codecs (`Project.js`, `Page.js`, `Sprite.js`) and the runtime
  (`Runtime.js`, `Thread.js`, `Prims.js`, `Stage.js`).
* Documented the architecture, project format, block language and feature set:
  `docs/ORIGINAL_ARCHITECTURE.md`, `docs/PROJECT_FORMAT.md`,
  `docs/BLOCK_LANGUAGE.md`, `docs/FEATURE_INVENTORY.md`.
* Copied required artwork/audio assets from `src/app/assets` into
  `scratchjr-rust/assets` and licence/trademark notices into `third_party/`.

## Phase 2 — Rust foundation (complete)

* Created independent Cargo project `scratchjr-rust` beside the read-only
  reference.
* Chose `eframe`/`egui 0.31` with `glow` and documented alternatives in
  `docs/TECHNICAL_DECISIONS.md`.
* Split the crate into UI-independent core modules (`blocks`, `model`,
  `engine`, `storage`, `assets`, `audio`, `record`) and a separate `app` UI
  module.  The core library has no `egui` dependency.
* Added the native window entry point (`src/main.rs`) and virtual 1024×768
  canvas scaling.

## Phase 3 — Project model and stage (complete core)

* Implemented the original metadata wrapper, project data, pages, characters,
  text boxes, scripts and original JSON codec (`src/model.rs`).
* Implemented local persistence (`src/storage.rs`): create/open/save/rename/
  duplicate/delete, project media directories, atomic metadata writes,
  autosave and `.sjr` import/export.
* Implemented stage rendering (`src/app/stage.rs`), asset scanning and SVG/PNG
  rasterisation with caching (`src/assets.rs`, `src/app/gfx.rs`).
* Implemented lobby UI (`src/app/lobby.rs`), editor layout, stage drag and
  selection, page strip, background/character cards.

## Phase 4 — Visual programming interface (complete core)

* Block palette chrome and six categories with original artwork
  (`src/app/blocks_ui.rs`).
* Palette drag/tap insertion, stack drag, dock snapping (before/after/inside
  C-blocks), detach, whole-stack moves, right-click deletion, live running
  highlight.
* Parameter modals and popups (numbers, text, messages, speeds, pages,
  recorded sound indices).
* Scripts pane rendering of nested repeats and active block highlight.

## Phase 5 — Programming runtime (complete)

* Defined every block with arguments, bounds, shapes and icons in
  `src/blocks.rs`.
* Compiled scripts to compact bytecode and built a cooperative thread runtime
  at 32 ms ticks (`src/engine.rs`).
* Implemented every free-edition block primitive, concurrency, cancellation,
  messages, page transitions, audio waits, visibility fades, grow/shrink,
  movement/turn/hop timing, `stopmine`, loops and timer semantics.
* Shared audio backend `AudioBackend` with `SilentAudio` for deterministic
  tests and `SharedAppAudio` for wiring the desktop audio engine.
* Added 35 core unit tests and 9 public-API integration tests covering the
  required behaviours (56 tests total including 5 persistence tests).

## Phase 6 — Editing and multimedia (core complete, gaps recorded)

* Added official-layout raster character/background paint editor
  (`src/app/paint.rs`) with Path/Ellipse/Rect/Tri, pen sizes, bucket fill,
  select/move, continuous rotate, crop, Alt-eyedropper, component
  scissors/stamper, masked live camera viewfinder and section photo fill, 100-step undo/redo, inline
  rename and project-media persistence.  Editable SVG vector layers remain
  the main fidelity gap.
* Added full-screen image content library modal (`src/app/library.rs`) with
  draggable scrollbar and project-painted `custom_*` entries.
* Added text box creation/editing modal.
* Added microphone recording (`src/record.rs`) with 30-second cap, live
  waveform/level meter, post-stop waveform trimming and WAV playback.
* Added splash/first-run prompt, Samples gallery, localized Guide and
  Settings language picker to the lobby (`src/app/lobby.rs`), plus
  full-project undo and block copy/paste/duplicate in the editor.

## Phase 7 — Compatibility, refinement and delivery (complete with noted limits)

* Verified original-format project JSON round-trips, `.sjr` export/import with
  library and custom media, and persistence across process restarts.
* Cleaned formatting/clippy warnings; added lifecycle save on exit/back.
* Added integration tests for project load/edit/save and engine scenarios.
* Wrote README, technical decisions, porting plan and final report.
* Remaining fidelity/refinement candidates (not required for the core
  acceptance flow): vector paint tools (shapes/stamps/camera/crop), script
  undo/redo and workspace scrolling, lobby help/settings/sample gallery,
  script copy/paste, PNG thumbnails, alpha-mask touch collision, masked live
  camera mode, accurate library centring and `.app` bundle packaging (ad-hoc
  signed; notarization needs credentials) are implemented; remaining gaps are
  notarization credentials and script zoom/pan. This is a desktop-only port:
  multi-touch and iOS/Android builds are intentionally out of scope.

## Verification strategy

* **Behavioural reference**: expected values come from reading
  `Runtime.js`/`Thread.js`/`Prims.js` and are asserted at exact tick/position
  boundaries rather than eye-balling screenshots.
* **Engine**: ticks are deterministic and headless; `SilentAudio` gives fixed
  sound durations; tests cover each primitive family, timing, concurrency,
  cancellation, messages, pages and persistence.
* **Persistence**: temp-directory stores verify save/load/rename/duplicate/
  delete and `.sjr` export/import, including media bytes in the zip.
* **UI**: manual end-to-end checks with real pointer events and screenshots
  (launch → lobby → open project → blocks/stage/pages/toolbars) plus build and
  clippy/test gates.

## Risk log / follow-ups

1. **Paint editor fidelity** is the largest visual gap.  The architecture keeps
   `PaintSession` isolated so a vector/SVG implementation can replace the
   raster backend without touching project storage.
2. **Touch collision** uses geometry; alpha-mask stamping would close the gap.
3. **Long script stacks** need workspace scrolling or paging.
4. **Undo/redo** for script edits and sprite/page operations is not built; the
   model is plain Rust data, so snapshots can be added in the editor layer.
5. **Samples/help/settings**: original lobby extras are not ported yet.
6. **Package**: a signed `.app` is outside Cargo; the binary runs locally and
   instructions for an ad-hoc bundle are in README.
## Round 2 completed work

* Editable SVG vector paint layers (Path/Ellipse/Rect/Tri) with select/move/rotate/delete; raster tools flatten with undo.
* Live AVFoundation macOS camera helper (`native/CameraCapture.app`) streaming preview frames with close/flip/snapshot controls inside the original masked camera view.
* PNG project thumbnails rendered on save and embedded in `.sjr` + lobby previews.
* On-canvas text sprite resize handles.
* Pixel alpha-mask `ontouch` collision provider (`StoreMaskProvider`).
* Native SQLite backend (`ScratchJr.db`, original schema) with automatic legacy migration.
* Ad-hoc signed `dist/ScratchJr.app` bundle builder + notarization script.
* Remaining environment constraint: no Apple Developer ID for notarization (ad-hoc signed `.app` works locally). Desktop-only scope; multi-touch/mobile builds removed.
