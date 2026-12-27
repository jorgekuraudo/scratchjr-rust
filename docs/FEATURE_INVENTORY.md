# Feature Inventory

Status legend: **Implemented** — works end-to-end in the Rust app and is
covered by code/tests; **Partial** — core workflow exists but differs or lacks
secondary controls from the original; **Deviation** — intentionally different
implementation with a documented reason; **Missing** — not present in this
port yet.

## 1. Application shell and navigation

| Feature | Status | Notes / implementation |
| --- | --- | --- |
| Native local desktop app (no browser/Electron/WebView) | Implemented | `eframe` + `egui` 0.31/glow, 1024×768 design canvas scaled to the window (`src/main.rs`, `src/app/mod.rs`). |
| Offline operation, no account/cloud/telemetry | Implemented | No network code or network dependencies; projects live locally. |
| Splash/credits screen and first-run usage question | Implemented | `src/app/lobby.rs`: `start/rays.png` + funky characters + `ScratchJrLogo.svg` + `creditsText.png` splash auto-advances after 2.7 s (click after 450 ms); fresh profiles then ask "Where are you using ScratchJr?" with School/Home/Other/Don't ask again. Answer and language persist in `<data-dir>/lobby_prefs.json`. `SCRATCHJR_RUST_SKIP_SPLASH=1` skips the splash. |
| Help / getting-started / settings (gear) screens | Implemented | Top-bar tabs: **Samples** gallery (8 bundled starters with localized titles), **Guide** (book) with About/Interface/Paint/Blocks footer tabs and scrollable localized text, **Settings** (gear) with 12 languages, orange active state and `languageConfirm.svg`; selection persists and switches all guide/lobby text. |
| Project lobby ("Home") with live page previews | Implemented | `src/app/lobby.rs`; official cream background, `scratchJrlogo.svg` + Home/Samples/Settings/Guide top bar, orange "My Projects" band, continuous-scrolling project grid (mouse wheel + draggable scrollbar), live page-1 preview, title under each card, hover/long-press `closeit.svg` delete badge, compact orange-band Rename/Duplicate/Delete actions when a project is selected. |
| Create project | Implemented | New Project tile; names increment (`Project 1`, `Project 2`, …). |
| Open project | Implemented | Click a tile; editor loads from disk. |
| Rename project | Implemented | Tile action menu with ScratchJr-styled custom modal text input. |
| Duplicate project | Implemented | Deep-copies project JSON and media files under a new id/name (`copied` naming). |
| Delete project | Implemented | Long-press (~450 ms) a tile to show the `closeit.svg` badge and tap it to delete directly; compact Delete action/confirmation remains as a desktop path. |
| Lobby Import button | Removed | Matches the original app: no Import button or file picker in the lobby (storage APIs remain for samples/tests). |
| Lobby Export action | Removed | Matches the original app: no save/export action button in the lobby. |
| Library/sample gallery tab in lobby | Implemented | Samples tab shows the 8 bundled story starters (Farm, Farm Race, Bump, Sea, Deep Sea, Dance, Animal Race, Hide and Seek) in the original wood-frame 4×2 grid; clicking imports and opens the project. |
| Bundled sample projects | Implemented | `storage.rs` imports sample arrays, localizes `key_farm_*` sprite/text markers and `SAMPLE_<name>` project names using the active locale/preferences, and resolves `samples/<file>` assets through `library_asset_path`. Tested for Farm in English and Chinese. |

## 2. Editor layout and toolbar

| Feature | Status | Notes |
| --- | --- | --- |
| Original stage proportions and visual hierarchy | Implemented | 1024×768 CSS geometry from the original web app: 480×360 stage at virtual `(287,74)` on `#F5F2F7` with 1 px `#AAAAAA` border; `fliplogo.svg` logo + Home button; six 64×64 toolbar buttons; original `viewOn/viewOff/newsprite2`, `pageOn/pageOff/newpage/num*` cards directly on the patterned background; palette tray + 0.75-scale blocks at y=470; white scripts sheet from y=534 with character watermark (bundled SVG characters use the exact original `SVGTools.getWatermark` white-fill/#B3B3B3-stroke conversion, painted PNG characters a silhouette/edge approximation); top-right `info.svg` corner. |
| ScratchJr logo returns to lobby (saves first) | Implemented | Confirmation not required; saves if dirty and stops runtime. |
| Grid toggle | Implemented | Original grid artwork over stage. |
| Fullscreen toggle | Implemented | Native viewport fullscreen command. |
| Background library button | Implemented | Opens the full-screen background chooser; its header brush button opens the paint editor for the current background or a new one. |
| Add text button | Implemented | Adds text sprite at `textstartat` (advancing/wrapping like the original) and opens the inline on-canvas blue text panel. |
| Palette block labels | Implemented | Number/text argument labels use the original `Number-01.png` / `Text-01.png` pill artwork with 12px regular #77787b text; script arg num/text fields use `.numfield`/`.textfield` colors, radii and Verdana 14px regular #77787b text. |
| Reset button | Implemented | Stops non-touch scripts and sends current-page sprites home. |
| Green flag / stop button | Implemented | Green flag resets page and starts `onflag`/`ontouch`; shows stop icon while runnable threads exist; click stops all. |
| Zoom/responsive scaling | Implemented | Uniform virtual-canvas scale with letterboxing; min window 720×540. |
| Desktop pointer input | Implemented | Mouse/trackpad pointer and keyboard input through the frame-level `FrameInput`. Multi-touch and touchscreen input are intentionally not implemented; this is a macOS desktop port. |

## 3. Project model, pages and stage

| Feature | Status | Notes |
| --- | --- | --- |
| Original project/page/sprite data model and JSON codec | Implemented | `src/model.rs`; fields and defaults mirror `Page.js`/`Sprite.js`/`Project.js`. |
| Create/add page after current | Implemented | New page gets default Tic mascot; page ids `page N`, renumbered. |
| Switch page via thumbnails | Implemented | Stops runtime and loads target page threads (reset + `onflag`/`ontouch` start). |
| Delete page | Implemented | Last page protected; delete badges appear in long-press shuffle mode (immediate delete), replacing the earlier confirmation dialog. |
| Project thumbnail PNG + page previews | Implemented | `src/thumbnail.rs` software-renders a 192×144 PNG of page 1 on save (stored in `PROJECTFILES` and `thumbnails/thumb_<id>.png`, embedded in `.sjr` export and shown in the lobby). Page cards inside the editor remain live previews; page reordering is not implemented. |
| Character rendering on stage | Implemented | SVG rasterised by `resvg`/`tiny-skia`, PNG/JPEG decoded by `image`; handles position, scale, angle, flip, opacity. |
| Background rendering | Implemented | Library and project background media; optional tint for sky/plain defaults. |
| Text sprite rendering | Implemented | Text, colour and font size rendered with platform font; no word-art SVG export. |
| Stage coordinate system (480×360, centre coordinates, wrap) | Implemented | Exact constants and `Sprite::wrap`. |
| Drag characters on stage and commit home position | Implemented | Drag updates `x/y`, commits `home_x/home_y/home_flip` on release with snap/grid display; tap triggers `onclick`; double-click opens editor. |
| Top-bar “full screen” hides panels? | Deviation | Rust uses native fullscreen only; original fullscreen mode may collapse browser chrome. |
| Stage resize / orientation adaptation | Partial | Fixed 480×360 logical stage scaled responsively; no alternate aspect layouts. |

## 4. Programming interface (blocks)

| Feature | Status | Notes |
| --- | --- | --- |
| Six colour categories with original tab art | Implemented | Category icons and colours from `BlockSpecs`; palette strip recolours by category. |
| All free-edition block artwork, icons and shapes | Implemented | Original `blocks/`, `eh/`, `blockicons/`, `categories/` SVGs/PNGs reused. |
| Palette contents per category | Implemented | Matches `PALETTES`; sound palette generated from selected sprite sounds + recorded slots. |
| Drag block from palette into workspace | Implemented | Ghost stack follows pointer; drop on workspace inserts; tap also inserts. |
| Snap to dock / connect below and into repeat C-block | Implemented | `blocks_ui.rs` dock resolution (`nearest_dock`, `apply_drop`, before/after/inside). |
| Move whole script stack | Implemented | Dragging any workspace stack moves it as a unit; detach from parent and re-dock on release. |
| Delete block stack | Implemented | Right-click a block removes that block/sub-stack (and confirms/removes sprites on right-click). |
| Script workspace limited to selected sprite | Implemented | Workspace shows active sprite's scripts, like the original single-sprite pane. |
| Block parameter selectors | Implemented | Modal number editor, text editor, message colour popup, speed popup, page number popup, recorded-sound index popup. Bounds follow block specs. |
| Live block highlight during execution | Implemented | `Runtime::active_paths` drives highlighted SVG variants for running blocks. |
| Workspace panning/zoom and multi-script auto-layout | Partial | Mouse wheel scrolls scripts vertically and rendering/hit-testing account for `script_scroll`; no zoom or free horizontal panning and no automatic layout beyond stored block coordinates. |
| Undo/redo of block edits | Implemented | Palette `undo.svg`/`redo.svg` icons plus Cmd+Z, Shift+Cmd+Z and Cmd+Y. History now stores up to 80 full `ProjectData` + selection snapshots, covering script edits, palette inserts/moves/detaches/deletes, page/sprite creation and deletion, text sprite edits, painted character/background saves, library additions and recorded audio. Paint editor has its own 100-step raster undo/redo. |
| Block duplication/copy | Implemented | `Cmd+C` copies the hovered stack to a block clipboard, `Cmd+X` cuts it with project undo, `Cmd+V` pastes at the pointer with dock snapping, and `Cmd+D` duplicates the hovered stack with an offset. |
| Caret/debug blocks in UI | Missing | Decoded/ignored for compatibility; never created by editor. |

## 5. Programming runtime

| Feature | Status | Notes |
| --- | --- | --- |
| 32 ms tick clock and real-time accumulator | Implemented | `Runtime::tick` / `Runtime::update`; 0.5 s catch-up cap. |
| Sequential execution | Implemented | Bytecode compiler + subroutine-style stack in `engine.rs`. |
| Multiple independent concurrent scripts | Implemented | Thread vector stepped cooperatively every tick. |
| Start triggers `onflag`, `onclick`, `ontouch`, `onmessage` | Implemented | Green flag, stage tap, bump monitor, matching message restart. |
| Stop behavior (stop button, `stopmine`, thread cancellation) | Implemented | `stop_all`, `stopmine`, `endPrim` finalisation, handle cleanup. |
| `repeat` and nested repeats | Implemented | Per-instruction counters; `repeat 0` runs once. |
| `forever` | Implemented | Loops to first executable block; cancelled by stop/green flag/page switch. |
| `wait` timing | Implemented | `round(n * 3.125)` ticks; isolated to owning thread. |
| Motion `forward/back/up/down/right/left/hop/home` | Implemented | Original step sizes, speed factors, 30° snapping, hop list, status-bar clamp, wrap. |
| Looks `show/hide/grow/shrink/same/say` | Implemented | Fade timing, home state updates, balloon duration; renderer draws fading frames. |
| Sound `playsnd/playusersnd` | Implemented | Shared audio backend, waits for completion, missing-sound skip. |
| Messaging `message`/`onmessage` | Implemented | Sender waits for matching receivers plus 2-tick tail. |
| Page transition `gotopage` | Implemented | 2-tick delay, stops all, switches page, auto-starts new page. |
| `setspeed` | Implemented | `2^arg` (1/2/4) affecting subsequent timings. |
| `endstack` | Implemented | 10-tick delay then ends script. |
| Touch collision (`ontouch` bump) | Implemented | Uses the original 1.5× effect box prefilter and pixel alpha-mask intersection from rasterised artwork (`StoreMaskProvider` in the app); headless tests without a mask provider fall back to oriented-rectangle SAT. Text sprites excluded and hidden sprites ignored. |
| `say` balloon visual layout | Partial | Speech balloon drawn natively; size/outline approximate original CSS balloon, no multi-line wrapping parity tests. |
| Global `stopall` block | Missing | Global stop is the toolbar stop button; no palette block to emit `stopall`. |
| Script debug stepping / caret mode | Missing | Not exposed. |

## 6. Character, background and text editing

| Feature | Status | Notes |
| --- | --- | --- |
| Character chooser with scrollable asset grid | Implemented | `src/app/library.rs`; official full-screen `libframe` with `pagebkg.png` top bar, centred blue titled current selection, brush/OK/cancel actions, a 5-column grid of 188px cells centred in the 1004px scroll viewport with the original 164×133 `thumbOn/Off.png` frames, 120×90 artwork centred inside each frame (using the bundled pre-rendered `pnglibrary` thumbnails), draggable scrollbar and wheel scrolling, and project-painted `custom_*` characters/backgrounds prepended as selectable items. Tap once to select, tap again or OK to confirm; no category tabs. |
| Background chooser | Implemented | Same full-screen chooser with background previews and custom background entry. |
| Add character from library | Implemented | Adds to current page at default centre/size, selects it, marks dirty. |
| Paint editor visual layout | Implemented | Matches official character paint screenshot: patterned `pagebkg.png`; undo/redo circles, centred white inline-name pill (characters), green check; white workspace with original canvas-fit/zoom and 12/48 px character or 24 px background grid composited over the light `#F5F2F7` paper; left Path/Ellipse/Rect/Tri + five pen sizes; right Select/Rotate/Stamper/Scissors/Camera/Bucket; 40 original swatches in two rows with ink-splash selection. Opening the editor suppresses the opening pointer gesture so it cannot fill the fresh canvas with the bucket tool. |
| Paint custom character | Implemented (with compatible SVG layer format) | Freehand Path and Ellipse/Rect/Tri shapes are editable vector layers; Select/Rotate pick, drag, rotate and delete layers; Bucket/Select-raster/Rotate-raster/Crop/Scissors/Stamper/Camera flatten layers with undo restoring them. Saved as SVG with embedded PNG base + `sj-vector-layers`; re-opening custom SVG restores editable layers. 40-colour palette, five pen sizes, 100-step undo/redo, inline name, original masked live camera viewfinder that fills the tapped section with the captured photo, Alt-click eyedropper and `Cmd+Shift+X` crop. This port's layer metadata differs from the original ScratchJr SVG paint format. |
| Paint background | Implemented | Same vector/raster editor with a 480×360 light canvas, no name pill; saves editable SVG background and assigns it to the page. |
| Paint existing library character/background | Implemented | Brush button is shown in both choosers; rasterises the selected library asset (or starts a blank 300×240 character when none is selected) into the editor; saving adds/creates a custom SVG project copy, leaving the library asset untouched. |
| Camera capture, crop, eyedropper, vector layers | Implemented | With the Camera tool active, tapping a section opens the original-style camera mode: solid dark backdrop, artwork masked except for a hole over the tapped section showing the live mirrored feed (cover-fit in the target bounds expanded 20px), close button top-left, flip top-right when multiple cameras exist, shutter bottom-centre. The snapshot fills only that section (undoable) and returns to Select. Uses bundled `CameraCapture.app` (AVFoundation preview stream + JPEG snapshot, `NSCameraUsageDescription`); if permission is denied or no camera is present a notice is shown. Alt-click samples colour; crop-to-selection; editable SVG vector layers for Path/Ellipse/Rect/Tri. |
| Saved custom media persistence | Implemented | `characters/custom_char_<millis>.png`, `backgrounds/custom_bg_<millis>.png` in project media; updates sprite md5/name/size or page background. |
| Text box creation and editing | Implemented | Original inline `activetextbox` panel anchored above the text sprite: white rounded input, AAA word-size fly-out (original 6 sizes; selected yellow), paint-can ten-colour fly-out with original swatch rims and ink-splash selection, On/Off icon states. Single tap edits existing text, Enter/blur commits, Escape closes menu/cancels, 50-char limit. Renders on stage, draggable like a sprite. |
| Text direct manipulation / resize handles | Implemented | Selected text sprite shows on-canvas corner handles; dragging scales font size. |
| Character naming edits | Implemented | Inline white name pill in the character paint editor (click, type up to 25 chars, Enter/click-outside commits, Esc cancels, fresh typing replaces); saving updates the sprite name. |
| Long-press shuffle delete badges | Implemented | Holding a character or page card ~480 ms without moving enters shuffle mode: cards wobble, `closeit.svg` badges appear on all cards while more than one exists, and clicking a badge deletes immediately; clicking elsewhere exits. Right-click character delete still opens the confirmation dialog. |
| Project info corner | Decorative only | Top-right `info.svg` corner is painted for visual parity, but there is no Project Information dialog or rename feature in the editor. |

## 7. Audio

| Feature | Status | Notes |
| --- | --- | --- |
| Library sound playback | Implemented | `rodio` output; resolves WAV/MP3 from bundled assets and project media. |
| Recorded voice capture | Implemented | `cpal` input, 16-bit mono WAV encoding (hand-written RIFF writer), 30-second cap, live recording overlay with 48-bucket waveform, vertical level meter, timer and Stop/Cancel; persists `sounds/rec_<millis>.wav`. |
| Recording attached to sprite | Implemented | Appends filename to sprite `sounds` (max 6); palette exposes recorded sounds and `playusersnd` selects by index. |
| Playback during scripts | Implemented | `AudioBackend` shared with UI; waits for completion and stops handles on thread cancellation. |
| Native microphone permission prompt | Implemented at OS level | First `cpal` capture triggers macOS microphone permission; app bundle should declare `NSMicrophoneUsageDescription` (see README). |
| Waveform display / trimming / volume meter | Implemented | After Stop, a 72-bucket waveform trim screen shows orange draggable start/end handles and duration; trimming encodes only the selected sample range to WAV and commits project undo history. Live overlay shows waveform peaks and current input level. |
| Sound editor / sound library preview audition | Partial | UI tap sounds and script playback exist; no dedicated sound library management screen. |

## 8. Persistence, compatibility and assets

| Feature | Status | Notes |
| --- | --- | --- |
| Local automatic save | Implemented | 0.9 s debounce after edits; save on leaving editor; save on window close via `on_exit`. No explicit Save command or shortcut. |
| Original project JSON import/export | Storage API only | `Project::from_wrapper` accepts object or string `json`, bare data JSON, and `.sjr` zip; no lobby UI. |
| Original `.sjr` import/export with media | Storage API only | Self-contained export/importer used by tests and sample loading; no lobby UI. |
| Original SQLite/file store compatibility | Implemented | Native `ScratchJr.db` via system SQLite with the original `PROJECTS`, `USERSHAPES`, `USERBKGS`, `PROJECTFILES` schema (incl. `ISGIFT` migration, `DELETED` soft delete). Media is mirrored as base64 in `PROJECTFILES` and also in `projects/<id>/media/` for fast rendering; legacy JSON-only project folders migrate automatically on first launch. |
| Asset catalogue loading | Implemented | `src/assets.rs` scans `assets/lib` and media metadata; SVG rasterisation with `resvg`; in-memory texture cache (`egui` texture handles) via `UiEnv`. |
| Asset cache eviction / memory bounds | Missing | Textures are cached for the session; no LRU eviction (fine for the bundled library size). |
| Licence and attribution notices | Implemented | `third_party/` contains original LICENSE/TRADEMARKS and notice; README repeats attribution. |
| App bundling / `.app` icon / notarization | Partial | `scripts/build_macos_app.sh` builds `dist/ScratchJr.app` (assets + `CameraCapture.app` helper bundled, `NSCameraUsageDescription`, ad-hoc signed and verified) plus `dist/ScratchJr.app.zip`. Notarization cannot be performed here (no Developer ID identity/credentials); `scripts/notarize_macos_app.sh` runs Developer ID signing + notarytool + stapler once credentials exist. |

## 9. Testing and engineering

| Feature | Status | Notes |
| --- | --- | --- |
| Headless engine tests | Implemented | 35 unit tests in core modules (including sample-project localization/asset resolution) + 9 integration tests in `tests/engine_integration.rs`. |
| Persistence / `.sjr` integration tests | Implemented | 5 tests in `tests/project_persistence.rs`; total suite 56 tests. |
| UI automation tests | Missing | UI is validated manually via screenshots/interaction; engine and persistence are headlessly tested. |
| `cargo fmt` / `cargo clippy` clean | Implemented | No clippy warnings across `--all-targets`. |
| Release build on Apple Silicon | Verified | See README / final report for build and test outputs. |