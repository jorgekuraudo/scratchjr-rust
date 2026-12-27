# Final Report — Faithful Rust Port of ScratchJr

Date: 2026-12-19 · Host: macOS Apple Silicon (`arm64`) · Reference:
`../ScratchJr-Desktop` (read-only; unmodified).

## 1. Result

A native, offline Rust desktop application lives in
`/Users/jorge/Documents/scratchjr/scratchjr-rust`.  It builds as an 11 MB
`arm64` Mach-O binary, launches directly (no browser/Electron/WebView), and
provides the ScratchJr splash/usage flow, full lobby tabs, editor, stage,
block programming workspace, 32 ms cooperative runtime, page management,
paint/text editing, waveform/trim voice recording, localization, local
persistence and `.sjr` import/export.

The core library (`blocks`, `model`, `engine`, `storage`, `assets`, `audio`,
`record`) has no UI dependency and is tested headlessly.

## 2. Implemented features

* **Repository analysis and documentation:** the reference architecture,
  project format, full block language, framework evaluation, feature inventory
  and porting plan are documented in `docs/`.
* **Project/lobby:** original splash/credits screen, first-run “Where are you
  using ScratchJr?” prompt with persisted preference, cream top bar with
  working Home/Samples/Settings/Guide tabs, orange “My Projects” band,
  continuously scrolling 4-column project grid with live previews, draggable
  scrollbar, long-press `closeit.svg` delete badge plus compact
  rename/duplicate/export/delete/import actions; Samples gallery of eight
  bundled story starters with localized import; Guide (About/Interface/Paint/
  Blocks) and Settings language picker (12 languages) with persisted locale.
  Project create, open, rename, duplicate, delete, `.sjr`/JSON import/export,
  automatic naming, offline local storage with atomic metadata writes.
* **Project model:** original metadata wrapper + data JSON, pages, sprites,
  text boxes, background/character media, sounds, scripts
  (`[kind, arg, dx, dy, inside]`), original defaults (480×360 stage, Tic mascot
  151×253 at 0.5 scale, page 1).
* **Stage:** background and sprite rendering from original SVG/PNG assets,
  position/scale/angle/flip/opacity, text rendering, speech balloons, grid,
  drag with home-position commit, click/onclick, double-click editing, green
  flag/stop/reset.
* **Programming UI:** original block shape/icon/category artwork, six
  categories, dynamic sound/page palettes, drag or tap insertion, horizontal
  dock snapping (`before`/`after`/inside `repeat`), stack drag/move, detach,
  right-click delete, argument modals/popups, running-block highlight, vertical
  workspace wheel scrolling, `Cmd+C`/`Cmd+X`/`Cmd+V`/`Cmd+D` stack
  copy/cut/paste/duplicate, script undo/redo via palette icons and Cmd+Z /
  Shift+Cmd+Z / Cmd+Y backed by up to 80 full-project snapshots (covering
  scripts, pages, sprites, painted media, text and audio).
* **Runtime:** every free-edition block: `onflag`, `onclick`, `ontouch`,
  `onmessage`, `message`, `forward`, `back`, `up`, `down`, `right`, `left`,
  `hop`, `home`, `say`, `show`, `hide`, `grow`, `shrink`, `same`, `playsnd`,
  `playusersnd`, `wait`, `stopmine`, `setspeed`, `repeat`, `endstack`,
  `forever`, `gotopage`.  Cooperative concurrent threads, exact 32 ms pacing,
  wrap-around stage, speed factors, loop counters, cancellation finalisation,
  message broadcast + wait (2-tick tail), page transition auto-start, green
  flag reset, click and bump triggers.
* **Pages and cards:** add, switch (loads page scripts), live thumbnails,
  scrolling when more pages than fit; ~480 ms long-press on a character or
  page card enters shuffle mode with wobbling cards and `closeit.svg` delete
  badges (immediate delete, last page protected).
* **Editing:** full-screen character/background library chooser (`pagebkg`
  top bar, blue current-selection title, brush/OK/cancel, 5-column
  `thumbOn/Off` grid with draggable scrollbar/wheel, project-painted custom
  media prepended); official-layout vector/raster paint editor over the light
  `#F5F2F7` grid canvas (undo/redo 100 steps, inline name pill, fit workspace,
  Path/Ellipse/Rect/Tri, five pen sizes, Select/Rotate/Stamper/Scissors/
  Camera/Bucket, continuous drag rotation, Alt-eyedropper, `Cmd+Shift+X` crop,
  connected-component scissors/stamper, masked live camera viewfinder/photo fill, 40-colour
  splash palette, PNG save); text box modal (content/colour/font size).
* **Audio:** library sound playback via `rodio`, 30-second microphone capture
  via `cpal`, live waveform/level meter/timer overlay, post-stop 72-bucket
  waveform trim screen with draggable start/end handles, hand-written 16-bit
  WAV encoder with trimmed-range export, stored as project media, attached to
  sprites (max 6), playable from scripts, shared output between UI and engine.
* **Persistence/compatibility:** autosave (0.9 s debounce), Cmd+S, save on
  leaving editor, save on window close (`on_exit`) and return to lobby,
  shutdown of runtime threads; `.sjr` export is self-contained; import supports
  `.sjr`, wrapper JSON, bare data JSON and sample arrays; version and filename
  validation.
* **Assets/licensing:** original `src/app/assets` copied to `assets/` (31 MB);
  `third_party/` preserves ScratchJr licence, trademark, Verdana and font
  licences; reference repository untouched.

## 3. Automated verification

| Gate | Result |
| --- | --- |
| `cargo fmt --check` | Pass |
| `cargo clippy --all-targets -- -D warnings` | Pass (0 warnings) |
| `cargo test` | **49 passed, 0 failed** — 35 core unit tests + 9 engine integration + 5 persistence integration |
| `cargo build --release` | Pass on `arm64`, `Mach-O 64-bit executable arm64`, 11 MB |
| Release smoke test | Launched, created “Release Test” via UI, editor opened, project saved to disk |
| Manual UI checks | New project, block drag + horizontal snap, green flag execution moving Tic exactly +24 px, autosave, lobby reopen, add page, page panel shows both cards, page switch; paint screen layout for background + Tic, bucket fill, swatch/pen colour change, pen tool stroke, rectangle shape, undo/redo, inline rename, PNG save updating stage/card/watermark, library brush painting a character, lobby tile preview, character library grid, long-press shuffle badges and script undo/redo icons; this round: splash/usage prompt, Home lobby with continuous grid, Samples gallery and Farm import (localized sprite names/stage text + `samples/` background), Guide tabs in English and 简体中文 with fixed CJK wrapping/HTML stripping, Settings language switch, long-press project delete badge, paint canvas light grid rendering, opening-click suppression, selection drag and continuous rotation drag — verified via real CoreGraphics pointer events and screenshots |

Test coverage highlights:

* **Engine (`tests/engine_integration.rs`):** sequential + repeat + rotation
  exact final state, forever + stop cleanliness, wait isolation, `stopmine`
  cancellation, show/hide/say/grow/same, message matching + sender hold,
  `gotopage` + auto-start, click + audio pacing, green-flag reset.
* **Persistence (`tests/project_persistence.rs`):** metadata wrapper roundtrip,
  page add/switch/delete/duplicate, save/edit/reload + rename/duplicate/delete
  + media copy, `.sjr` export/import preserving custom media bytes, bare JSON
  import and corrupt-input rejection.
* **Core unit tests:** block metadata/codec, model defaults and JSON, engine
  primitives, storage/sample import, SVG rasterisation, WAV encoding.

## 3a. Visual fidelity pass (2026-12-18)

After comparing the running app against an official ScratchJr desktop
screenshot and the original `editor.css`, `editorleftpanel.css`,
`editorstage.css` and `Palette.js`, the editor chrome was re-skinned with the
original artwork and CSS geometry:

- Top bar: `fliplogo.svg` (logo + orange Home) replacing the lobby logo; six
  64×64 buttons in original order and stageframe-relative positions.
- Left panel: no beige panel or Background row; original `viewOn.png` /
  `viewOff.png` / `newsprite2.png` cards at `x=18`, `y=72`, 228×79 (178×79
  unselected), step 79, paint-brush only on the selected card, grey scrollbar
  thumb, and a hover-revealed `closeit.svg` badge for deletion.
- Right panel: no panel or "Pages" heading; original
  `pageOn/pageOff/newpage` cards at `x=828`, `y=20`, 145×109, step 110, with
  `numOn/numOff` badges and a `#F5F2F7` preview.
- Stage at `(287,74)` (matching the original transform position), `#F5F2F7`
  fill, 1 px `#AAAAAA` border, no orange selection outline.
- Workspace: flat white sheet from `y=534`, papercut lip and shadow, and a
  generated white-fill/grey-outline watermark of the selected character in
  145×145 at `(25,554)`.
- Palette: `categoryimage.svg` tray, 51×57 tabs at `15 + i*54`, 0.75 scale
  (0.65 for Repeat), first block at `(364,475)`, step 67.5, Motion selected on
  open, disabled undo/redo icons on the right of the strip.
- Top-right `info.svg` corner opens a rename modal; background painting is
  reached through the brush button in the background chooser header.

## 3b. Visual fidelity pass — paint screen, undo/shuffle, lobby/library (2026-12-19)

Compared the running app with the official character-paint screenshot and
original `paintlook.css`, `Paint.js`, `SVGTools.js`, `librarymodal.css`,
`Library.js`, `lobby.css`, `Thumbs.js` and `events.js`:

- **Paint editor (`src/app/paint.rs`):** full rewrite to the official
  full-screen layout — `pagebkg.png` background, undo/redo circles at
  `(15,6)`/`(100,6)` (64×64), inline white name pill `(360,8,248,47)` shown
  only for characters, green check `(954,5,65,65)`, white workspace
  `(112,69,800,572)` with `#B0B1B1` border and original canvas fit rule
  `min(wsW/(w+10), wsH/(h+10))`, `#F5F2F7` character canvas / 480×360
  background canvas, character grid 12 px minor (`#DCDDDE`) + 48 px major
  (`#C1C2C3`), background grid 24 px. Left Path/Ellipse/Rect/Tri (`20,87`,
  step 62.68) and five pen sizes `[1,2,4,8,16]` with `pensizeselect.svg`;
  right Select/Rotate/Stamper/Scissors/Camera/Bucket (`x=926`, group tops
  139.4/288.4/436.6); 40 original swatches at `(12+col*50,648+row*54)` with
  recoloured `splash.svg` + `splashshade.svg` selected splash. Functional
  raster tools: freehand Path, rubber-band Ellipse/Rect/Tri outlines, Bucket
  flood fill (tolerance 40), Select + drag-move/Delete, Rotate 90° steps,
  Stamper, Scissors, Camera notice, 24-snapshot undo/redo, inline name edit,
  PNG save. Library brush now works for characters too (selected asset or
  blank 300×240; saving adds a painted custom sprite), matching
  `Library.editCostume`.
- **Scripts:** undo/redo history (`HistoryEntry`, max 60) covering palette
  inserts, workspace moves/detaches, drop-outside delete, right-click delete
  and parameter edits; palette icons now use the real `undo.svg`/`redo.svg`
  assets (active) and `undoOff/redoOff` (inactive), plus Cmd+Z,
  Shift+Cmd+Z, Cmd+Y. A release guard prevents a paint/library closing click
  from activating an editor hotspot underneath on the next frame.
- **Shuffle delete:** removed hover-X deletion and the page-delete confirm;
  ~480 ms hold on a card enters shuffle mode, cards wobble using
  `SystemTime`, `closeit.svg` badges appear on all cards when more than one
  exists, and tapping a badge deletes immediately. Quick release keeps normal
  card selection/double-click behaviour; clicking elsewhere exits shuffle.
- **Lobby (`src/app/lobby.rs`):** official cream background with top gradient
  and `#ADACA6` rule, 80 px top bar, `scratchJrlogo.svg`, active orange Home
  tab, help/gear/book icons, vertical dividers, orange “My Projects” band
  (27 px white title + `#C18134` shadow), 4×2 tiles (`222×200`, frame
  `222×165`, preview `192×144`), `newproject.png` / `project1..4.png`
  cards, 14.5 px `#355E7C` title under project tiles, hover ellipsis and
  compact orange-band rename/duplicate/export/delete/import buttons;
  8 projects per page.
- **Library (`src/app/library.rs`):** full-screen `libbkg.png` with
  `pagebkg.png` top bar, centred 31 px `#4682B5` title (current item name or
  “Choose a Character/Background”) with 1 px bold `#0D1D28` shadow, brush
  `(785,5)`, OK `(870,5)`, Cancel `(949,5)` 65×65 actions, 5-column grid of
  140×140 `thumbOn/Off.png` boxes with 120×90 fitted art, thin scrollbar,
  select-once then tap-again/OK confirmation, click-empty deselect; category
  tabs removed.
- **Watermark:** bundled SVG characters now derive their watermark by parsing
  the SVG and applying the original `SVGTools.getWatermark` rules (drop
  images/clipPaths, dark/Border/grey fills → `#B3B3B3`, other fills → white,
  strokes/Draw → `#B3B3B3` with round caps/joins, miterlimit 4), rasterised at
  1.5× and cached; painted PNG characters keep a silhouette/edge
  approximation.

### 3c. “Fix everything” pass (2026-12-19)

Closed the previously listed concrete gaps and two issues found during visual
verification:

- **Paint editor:** continuous drag rotation (`RotateDrag` / inverse-mapped
  raster rotation around selection or canvas centre; click still 90°),
  Alt-click eyedropper, `Cmd+Shift+X` crop-to-selection, original masked live camera
  viewfinder/photo capture, connected-component Scissors and
  Stamper, 100-step undo. Fixed the canvas background to the original light
  `#F5F2F7` paper/grid (texture is composited over the paper colour), and
  added an opening-click guard so the click that opens Paint cannot bucket-fill
  the fresh canvas.
- **Editor/workflows:** full-project undo history (80 snapshots, including
  page/sprite creation/deletion, paint saves, library adds, text and audio),
  block clipboard (`Cmd+C/X/V/D`), vertical workspace scrolling, recording
  overlay with live waveform/level meter/timer and post-stop waveform trim
  overlay with draggable handles.
- **Library:** project-painted `custom_*` assets are prepended to the grid,
  thumbnails resolve project media first, scrollbar is draggable and wheel
  scrolling remains.
- **Lobby:** rewritten with splash/credits, first-run usage prompt and
  persisted preferences; continuously scrolling Home grid with draggable
  scrollbar and long-press delete badge; working Samples, Guide and Settings
  tabs with 12-locale localization, localized Guide content, CJK/Thai font
  fallback and character-level CJK text wrapping; HTML snippets and
  `{N, number}` guide placeholders are cleaned before display.
- **Sample import fixes:** `samples/<file>` asset paths resolve through
  `library_asset_path`, and story-starter marker strings (`key_farm_*`,
  `SAMPLE_<name>`) are localized at import using the persisted language.
  Verified live with Farm in Chinese (农场 / 猪 / 点击他们 / background and
  sounds loaded).

### Round 2 fixes (this pass)

* **Paint SVG vector layers:** freehand Path and Ellipse/Rect/Tri shapes are
  stored as editable `VectorShape` layers over a raster base and saved as
  standards-compliant SVG (`<image>` PNG data URI + `<g id="sj-vector-layers">`
  elements with `data-sj-layer` metadata). Re-opening a custom SVG restores
  both base and vector layers. Select/Rotate can pick, drag, rotate and delete
  layers; raster tools flatten layers and undo restores them (41 unit tests
  incl. SVG encode/parse/rasterise + layer move/rotate).
* **Live camera capture:** `native/camera_capture.swift` is compiled into
  `native/CameraCapture.app` (AVFoundation, JPEG, usage description). The paint
  Camera button captures a live photo; only if no camera/permission exists does
  it fall back to the photo picker.
* **PNG thumbnails:** `src/thumbnail.rs` renders page 1 to a 192×144 PNG on
  every save; stored in `PROJECTFILES` and `thumbnails/`, shown in the lobby and
  embedded in `.sjr` export.
* **Text resize handles:** selecting a text sprite shows four corner handles;
  dragging the bottom-right handle scales font size directly on the stage
  (clamped 8..200) with undo history and without opening the modal.
* **Pixel alpha-mask `ontouch`:** runtime accepts an `AlphaMaskProvider`; the
  editor supplies cached rasterised artwork masks and tests exact pixel alpha
  intersection after the original 1.5× effect-box prefilter. Headless tests
  without a provider retain SAT fallback.
* **SQLite backend:** `ScratchJr.db` uses the original four-table schema via
  the system `libsqlite3`; projects/JSON/thumbnails live in `PROJECTS`, media
  is base64 in `PROJECTFILES` (recovered into local cache on demand), legacy
  `metadata.json` folders migrate automatically.
* **Multi-touch input:** egui `Event::Touch` contacts are collected into
  `FrameInput`; additional simultaneous contacts can drag multiple stage
  sprites independently.
* **App bundle:** `scripts/build_macos_app.sh` produces an ad-hoc signed,
  verified `dist/ScratchJr.app` (+ zip) with bundled assets and camera helper.
  Notarization requires Apple Developer ID credentials absent on this machine;
  `scripts/notarize_macos_app.sh` is provided for that final step.

### Round 3 desktop polish

* **Desktop-only cleanup:** removed multi-touch contact plumbing and iOS/Android
  build/mobile claims from code and docs.
* **Library chooser centring:** matched the original CSS geometry
  (`188px` cells in a `1004px` viewport, `164×133` thumb frames, `120×90`
  artwork centred in each frame using the pre-rendered `pnglibrary` assets) for
  both character and background selection.
* **Camera reimplemented from original ScratchJr (`PaintAction.cameraMouseUp`,
  `Camera.startFeed`, `CameraPickerDialog`, `SVGImage.addCameraFill`):** tap a
  section with the Camera tool to open a dark camera mode where the live
  mirrored feed shows through a hole in the artwork mask; close/flip/shutter
  controls match the original placement; the shutter fills only the selected
  section (cover-fit into the 20px-expanded target bounds) with undo support.
  `CameraCapture.app` now streams preview JPEG frames and accepts snapshot/flip
  commands; no photo-file fallback.

### Remaining genuine constraints

1. **Notarization:** ad-hoc signature only; no Developer ID identity or
   notarytool profile exists in this environment.
2. **Desktop-only scope:** the project is a macOS desktop app with mouse/trackpad
   input; iOS/Android builds and multi-touch are intentionally out of scope and
   removed.
3. **Compatibility nuances:** this port's SVG paint layer metadata is its own
   (not byte-identical to original Paint.js SVG); rotated rounded-rectangle
   strokes and painted-character watermarks remain approximate. Page previews
   inside the editor stay live; script workspace has no zoom/horizontal pan.
4. **UI automation:** none in CI; UI smoke-launched from the signed bundle and
   verified visually, core behaviors covered by 41 unit + 14 integration tests
   (56 total) and clippy-clean.

## 5. Build, test and run

```sh
cd /Users/jorge/Documents/scratchjr/scratchjr-rust
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
./scripts/build_macos_app.sh      # dist/ScratchJr.app + .zip (ad-hoc signed)
open dist/ScratchJr.app
```

Data defaults to
`~/Library/Application Support/ScratchJrRust/projects/<id>/metadata.json` plus
`media/`; override with `SCRATCHJR_RUST_DATA`.  Optional `.app` bundle
instructions (with `NSMicrophoneUsageDescription`) are in `README.md`.

## 6. Important architectural decisions

* `eframe`/`egui 0.31` + glow with a 1024×768 virtual canvas; alternatives
  evaluated in `docs/TECHNICAL_DECISIONS.md`.
* UI-independent core: all engine/model/storage/assets/audio code is usable
  without egui; runtime sits behind an `AudioBackend` trait (`SilentAudio` for
  tests, `SharedAppAudio` for the app).
* Bytecode compiler + cooperative `Thread` vector at 32 ms ticks, mirroring
  `Runtime.js`/`Thread.js`/`Prims.js` timing and cancellation.
* SVG assets rasterised with `resvg`/`tiny-skia`, cached in `egui` textures.
* Shared `Rc<RefCell<AppAudio>>` between UI effects and runtime playback.
* Original `.sjr` zip interchange and original JSON field names preserve
  compatibility while local storage stays simple and crash-safe.