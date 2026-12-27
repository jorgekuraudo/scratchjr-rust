# ScratchJr Rust

A native, offline Rust desktop reimplementation of **ScratchJr** (free
edition), built for macOS on Apple Silicon.  The visual programming language,
stage, project model, editors, persistence and `.sjr` compatibility are
implemented in Rust with a UI-independent runtime that can be tested and
reused headlessly.

Original ScratchJr Desktop (MIT/BSD-licensed, Copyright (c) 2016,
Massachusetts Institute of Technology) is used only as a read-only behavioural
and asset reference in `../ScratchJr-Desktop`.  See **License and attribution**
below.

## Highlights

* **Native:** `eframe`/`egui 0.31` with OpenGL (glow); no browser, Electron or
  WebView.
* **Faithful model:** original project/page/sprite JSON, scripts
  `[blocktype, arg, dx, dy]`, 480×360 centre-coordinate stage, 32 ms tick
  runtime.
* **Real block language:** all 28 free-edition blocks with original timing
  semantics (distance/turn/hop/speed factors, waits, repeat/forever, grow/
  shrink fades, speech balloons, sounds, messages, page transitions, stop).
* **Concurrent scripts:** cooperative thread engine with start triggers
  (`onflag`, `onclick`, `ontouch`, `onmessage`), `stopmine`, cancellation and
  partial-primitive finalisation.
* **Original artwork:** ScratchJr block shapes/icons/category art, stage and
  lobby chrome, library characters/backgrounds and sound effects.
* **Project life cycle:** splash + first-run usage prompt, Home lobby with
  continuous scrolling and long-press delete, Samples gallery, localized
  Guide, Settings language picker, pages, characters, backgrounds, text boxes,
  paint editors, voice recording with waveform/trim and automatic local saving.
* **Offline and local:** projects stored under
  `~/Library/Application Support/ScratchJrRust`; no accounts, cloud calls or
  telemetry.

## Requirements (macOS Apple Silicon)

* macOS 13+ on Apple Silicon (also builds on Intel macOS and Linux in
  principle; only macOS is verified).
* Xcode Command Line Tools (`xcode-select --install`) — provides the system
  linker/frameworks and `screencapture`/AppKit for the window.
* Current stable Rust toolchain via [rustup](https://rustup.rs)
  (`rustup target list --installed` should include the host
  `aarch64-apple-darwin`).
* CoreAudio is used through `rodio`/`cpal`; no Homebrew libraries are
  required.
* A microphone is only needed for voice recording.  macOS will prompt for
  microphone access on first recording.

## Build and run

From this directory (`/Users/jorge/Documents/scratchjr/scratchjr-rust`):

```sh
# debug build + run
cargo build
cargo run

# optimized native build (recommended)
cargo build --release
./target/release/scratchjr-rust
```

The binary finds assets relative to the executable, the current directory,
or `CARGO_MANIFEST_DIR`; you can also set:

```sh
export SCRATCHJR_RUST_ASSETS=/path/to/scratchjr-rust/assets
export SCRATCHJR_RUST_DATA=/path/to/custom/data-dir
```

To keep the release output on Apple Silicon, build for the host target:

```sh
rustup target add aarch64-apple-darwin   # only if missing
cargo build --release --target aarch64-apple-darwin
./target/aarch64-apple-darwin/release/scratchjr-rust
```

### Optional `.app` bundle (ad-hoc)

Running via Cargo is fully supported.  For a Finder-launchable app with a
microphone usage description:

```sh
cargo build --release
APP=dist/ScratchJr\ Rust.app
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/scratchjr-rust "$APP/Contents/MacOS/scratchjr-rust"
cp -R assets "$APP/Contents/Resources/assets"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>ScratchJr Rust</string>
  <key>CFBundleExecutable</key><string>scratchjr-rust</string>
  <key>CFBundleIdentifier</key><string>org.example.scratchjr-rust</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Record voice sounds for ScratchJr characters.</string>
</dict></plist>
PLIST
"$APP/Contents/MacOS/scratchjr-rust"
```

The asset lookup checks `../Resources/assets` from the executable, so the
copied `assets` folder is found when launched from the bundle.  Sign/notarise
normally for distribution.

## Tests and quality checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Current suite: **56 tests** — 42 core unit tests (blocks, model, engine,
storage, assets, audio, paint SVG, thumbnails, camera helper) and 14
integration tests:

* `tests/engine_integration.rs` — 9 headless scenarios (sequential/repeat/
  rotation, forever + stop, waits, `stopmine`, appearance/say, messages,
  page switch, click + audio pacing, green-flag reset).
* `tests/project_persistence.rs` — 5 tests (wrapper roundtrip, page
  operations, save/edit/reload/media, `.sjr` export/import, bare JSON import
  and invalid input rejection).

The engine tests use only the public library API and a deterministic
`SilentAudio` backend.  UI behaviour is exercised manually (see below).

## Using the app

### Lobby

* The app opens with the original ScratchJr splash/credits screen; a fresh
  profile then asks **Where are you using ScratchJr?** (School / Home / Other /
  Don't ask again). The answer and language are saved in
  `<data-dir>/lobby_prefs.json`.
* **Home** has a continuously scrolling project grid, a draggable scrollbar,
  live page-1 previews and the orange **My Projects** band (new project,
  rename/duplicate/delete when a tile is selected). Hold a project tile for
  ~0.45 s to reveal the delete badge and click it to remove that project.
* **Samples** shows the eight bundled story starters (Farm, Farm Race, Bump,
  Sea, Deep Sea, Dance, Animal Race, Hide and Seek). Clicking one imports it
  with localized names/stage text and opens the editor.
* **Guide** (book tab) has the original About / Interface / Paint / Blocks
  pages with localized text and wrapping; **Settings** (gear tab) switches
  between the 12 bundled languages (English, 简体中文, 日本語, 한국어, Español,
  Français, Italiano, Nederlands, Português, Svenska, ไทย, Català).
* Each project tile shows a live preview of page 1; compact orange-band actions
  provide **Rename**, **Duplicate** and **Delete**.

### Editor controls

* **Top bar:** ScratchJr logo returns to the lobby (saving first); grid
  toggle; fullscreen; background library; add text; reset stage; green flag /
  stop.
* **Left panel:** character cards (click to select, paintbrush on the selected
  card to paint); **Add Character** opens the full-screen character library
  (tap an item once to select, again or OK to confirm; its brush paints the
  selected character or a new one). Backgrounds are chosen/painted through the
  top-bar background button.
* **Shuffle delete:** hold a character or page card for ~0.5 s to enter
  shuffle mode — cards wobble and show `X` badges; tap a badge to delete
  immediately, or tap elsewhere to exit. Right-click still deletes a character
  or block stack with confirmation.
* **Pages panel:** live page previews; click to switch page (loads that
  page's `onflag`/`ontouch` scripts); the card with `+` adds a page.
* **Palette:** pick one of the six category tabs, then drag a block into the
  scripts area — or click a block to insert it.  Drag near a matching dock to
  snap before/after a block or inside a `repeat`; drag stacks to move them;
  drop outside the workspace or right-click to delete.  Click block argument
  fields (number, text, colour, speed, page, sound) to edit them. Undo/redo
  with the palette arrows or `Cmd+Z`, `Shift+Cmd+Z`, `Cmd+Y` (up to 80 full
  project snapshots, covering scripts, pages, sprites and painted media).
  `Cmd+C`/`Cmd+X` copy/cut the hovered stack, `Cmd+V` pastes at the pointer and
  `Cmd+D` duplicates it; the mouse wheel scrolls long scripts vertically.
* **Paint editor:** full-screen official layout with light `#F5F2F7` grid
  canvas, undo/redo (100 steps), inline name pill for characters,
  Path/Ellipse/Rect/Tri tools, five pen sizes, Select/Rotate/Stamper/Scissors/
  Camera/Bucket, 40-colour swatch strip with ink-splash selection and
  green-check save. Rotate supports continuous drag rotation around the
  selection/canvas; Alt-click is the eyedropper; `Cmd+Shift+X` crops to the
  current selection; Scissors removes the selection or connected colour
  component; Stamper copies a selection/component. Camera follows the original
  ScratchJr flow: tap a section of the character/shape, a full-screen dark
  camera view opens with the live mirrored feed visible through that section
  (the rest of the artwork masked), and the shutter fills the section with the
  captured photo (undoable); close and camera-flip controls sit in the top
  corners. The feed comes from a bundled macOS AVFoundation helper
  (`CameraCapture.app`); if permission is denied or no camera exists, a notice
  explains that the camera is unavailable. Freehand Path and
  Ellipse/Rect/Tri shapes are stored as editable SVG vector layers inside the
  saved `.svg` artwork; Select/Rotate can pick, drag, rotate and delete those
  layers, and raster tools flatten them (with undo restoring the layers).
* **Stage:** drag sprites to reposition; release commits the home position.
  Double-click a sprite to edit it (paint/text editor); single click triggers
  `onclick`.  Green flag runs the page; stop button halts everything.
* **Sound recording:** select a character, choose the Sound category, use the
  record slot. The overlay shows a live waveform, level meter and timer and
  stops at 30 s or with **Stop**; after stopping, a waveform trim screen lets
  you drag start/end handles and save the trimmed 16-bit mono WAV to the
  character.
* **Saving:** edits autosave after 0.9 s; leaving to the lobby and normal
  window close also save pending edits. There is no explicit Save command.

### Project storage

```
~/Library/Application Support/ScratchJrRust/
  ScratchJr.db                     # native SQLite, original 4-table schema
  projects/<id>/
    metadata.json                  # readable mirror of the DB JSON
    media/{characters,backgrounds,sounds,thumbnails}/
```

`ScratchJr.db` uses the original `PROJECTS`, `USERSHAPES`, `USERBKGS` and
`PROJECTFILES` tables; project JSON/thumbnail metadata live in `PROJECTS` and
every media file is mirrored as base64 in `PROJECTFILES`.  Override the root
with `SCRATCHJR_RUST_DATA`.  Projects persist across restarts; no network
access is used.

### Project format compatibility

* The storage layer retains the original-format `.sjr` and JSON conversion
  code for tests and bundled sample loading; the desktop UI does not expose
  Import, Export or a manual Save command, matching the original app.
* Local storage is the native SQLite `ScratchJr.db` with the original schema
  and `PROJECTFILES` base64 rows (plus a readable `metadata.json` mirror).

## Project layout

```
scratchjr-rust/
├── Cargo.toml / Cargo.lock
├── assets/              original ScratchJr artwork, sounds, fonts (reused)
├── third_party/         original LICENSE / TRADEMARKS / notices
├── docs/                architecture, format, language, decisions, inventory,
│                        porting plan and final report
├── src/
│   ├── lib.rs           UI-independent core exports
│   ├── main.rs          native entry point
│   ├── blocks.rs        block metadata, args, palettes
│   ├── model.rs         project model + original JSON
│   ├── engine.rs        bytecode + concurrent runtime + all primitives
│   ├── storage.rs       local store + .sjr export/import
│   ├── assets.rs        asset catalogue + SVG rasteriser
│   ├── audio.rs         playback + WAV encoder
│   ├── record.rs        microphone capture
│   └── app/             egui front-end (lobby, editor, stage, blocks_ui,
│                        library, paint, gfx)
└── tests/               headless integration tests
```

Documentation:

* `docs/ORIGINAL_ARCHITECTURE.md` — how the reference ScratchJr Desktop works.
* `docs/PROJECT_FORMAT.md` — JSON, `.sjr` and local store formats.
* `docs/BLOCK_LANGUAGE.md` — every block, parameters, timing and interactions.
* `docs/TECHNICAL_DECISIONS.md` — framework/dependency choices and rationale.
* `docs/FEATURE_INVENTORY.md` — implemented/partial/missing features and
  deviations.
* `docs/PORTING_PLAN.md` — phase status and follow-ups.
* `docs/FINAL_REPORT.md` — acceptance report, build/test results and known
  differences.

## Known limitations (summary)

* Paint artwork is saved as standards-compliant SVG: freehand Path and
  Ellipse/Rect/Tri shapes stay as editable vector layers (select, drag, rotate,
  delete) over an embedded raster base; paint-bucket, erase, crop and photo
  import flatten layers (undo restores them).  The original ScratchJr SVG
  paint files are not byte-compatible with this port's layer metadata (`.sjr`
  still exports/imports the same project JSON and media names).  The watermark
  for painted characters remains a silhouette/edge approximation, and rotated
  rounded-rectangle strokes are approximate.
* Camera capture uses a bundled AVFoundation helper (`CameraCapture.app`);
  the viewfinder shows the live feed only inside the tapped section, matching
  the original masked camera mode. If no camera is present or permission is
  denied, a notice is shown and no photo is inserted.
* `ontouch` uses pixel alpha-mask intersection supplied from rasterised sprite
  artwork (1.5× effect-box prefilter), matching the original `verifyHit`; the
  headless engine falls back to approximate oriented-box SAT only when no mask
  provider is installed.  Speech-balloon wrapping is a close native
  approximation.
* Script workspace scrolls vertically and supports copy/cut/paste/duplicate;
  there is no workspace zoom or free horizontal panning.
* Text sprites use the original inline on-canvas text box: tapping a text
  sprite opens the blue panel above it with the white rounded input, AAA size
  menu (16/24/36/48/56/72) and paint-can ten-colour palette with ink-splash
  selection; Enter or clicking outside commits and Escape cancels. Selected
  text sprites also have direct on-canvas corner resize handles.
* All app dialogs/notices (project naming/rename, delete confirmation,
  parameter prompts, errors and toasts) are custom-painted in ScratchJr style;
  only the text-field caret/keyboard handling uses an invisible egui widget
  beneath the painted field.  The top-right yellow corner is decorative; there
  is no Project Information dialog in the editor.
* Project thumbnails are rendered to real 192×144 PNGs on every save, stored
  in `PROJECTFILES`.  Page previews inside the editor remain live.
* This is a macOS desktop application with mouse/trackpad input; touch
  screens, multi-touch gestures and iOS/Android builds are intentionally out of
  scope and not included.
* `dist/ScratchJr.app` is ad-hoc signed and launches locally.  Apple
  notarization requires a Developer ID certificate and notarytool credentials,
  which are not present in this environment; `scripts/notarize_macos_app.sh`
  performs the signing/submission/staple flow once credentials are supplied.
* No UI automation tests in CI; core engine, storage, vector SVG, thumbnails
  and sample-project import are tested headlessly.

See `docs/FEATURE_INVENTORY.md` for the complete status table.

## License and attribution

ScratchJr is a project of the MIT Media Lab and the Scratch Foundation.
ScratchJr artwork, sounds and other assets are reused from the open-source
ScratchJr Desktop repository under the terms in `third_party/ScratchJr-LICENSE.txt` and
`third_party/ScratchJr-TRADEMARKS.txt`; original copyright notices are preserved.  This Rust
port is an independent implementation for personal/educational use and is not
affiliated with or endorsed by MIT or the Scratch Foundation.  The ScratchJr
name and logo are trademarks; see `third_party/ScratchJr-TRADEMARKS.txt`.