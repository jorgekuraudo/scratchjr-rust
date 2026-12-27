# Technical Decisions

## 1. Framework evaluation for a native macOS ScratchJr

Requirements: native Rust window (no browser/Electron/WebView), custom 2D SVG
artwork and immediate-mode/scripted UI, drag-and-drop, animation at 60 fps,
audio output/capture, Apple Silicon performance, a small dependency graph and
a clean split between runtime and presentation.

| Option | Strengths | Problems for this project | Verdict |
| --- | --- | --- | --- |
| **eframe / egui 0.31 (glow)** | Pure Rust, immediate-mode custom painting directly onto a responsive canvas, built-in texture/SVG-free image pipeline, native winit/wgpu/glow backends, very fast iteration for bespoke ScratchJr layouts, easy drag/click state, Apple Silicon native. | Widgets are immediate-mode rather than retained, so controls are hand-painted (actually an advantage for faithful ScratchJr art); default fonts need custom registration; text layout is basic. | **Chosen** |
| Bevy | Strong ECS/game loop, good 2D sprites and input, cross-platform. | Heavy dependency tree and long build times; UI needs `bevy_ui`/third-party crates and still requires extensive custom widgets; overkill for a mostly static UI with a small child-friendly canvas; engine/UI coupling would take more work. | Rejected |
| Slint | Declarative retained UI, small runtime, good embedded story. | Not designed for free-form draggable block stacks and arbitrary custom painting; custom canvas/gesture work fights the declarative model; less natural for HTML-like absolute layout. | Rejected |
| macroquad | Tiny, simple 2D drawing and immediate loop. | Minimal widget/text/input infrastructure; no rich text editing or file dialogs; would require rebuilding text fields, scroll areas, modals and clipboard interaction. | Rejected |
| iced | Elm-style retained UI, pure Rust. | Custom canvas and drag/drop of complex SVG stacks is more awkward; more boilerplate for the many bespoke overlays (palette popups, paint canvas, recording overlay); heavier compile times. | Rejected |

### Why egui fits the fidelity target

The original UI is an absolutely positioned SVG/DOM canvas at 1024×768.  egui
lets the port paint every element itself with `Painter` calls at a virtual
1024×768 coordinate system, scaled uniformly to the window, while still using
egui only for text input modals and window plumbing.  All ScratchJr artwork is
loaded from the original SVG/PNG assets, rasterised once and cached as
textures, so the visual result stays close to the original rather than looking
like a generic toolkit app.

## 2. Core/UI separation

`src/lib.rs` exports the core library and the `app` module.  Core modules have
**no egui dependency**:

```
blocks.rs    block table, arguments, bounds, shapes, palettes
model.rs     project/page/sprite model + original JSON codec
engine.rs    bytecode compiler, threads, runtime, all primitive handlers
storage.rs   local store, project lifecycle, .sjr import/export
assets.rs    media-library scan, SVG rasteriser, raster decode
audio.rs     rodio output, sound resolution, WAV encoder
record.rs    cpal microphone capture, WAV capture buffer
app/         eframe/egui front-end only
```

`engine.rs` depends only on `blocks`, `model` and the `AudioBackend` trait.
Tests drive `Runtime::tick` directly without a window.

## 3. Rendering and layout

* **Virtual canvas**: all UI geometry is authored in 1024×768 virtual pixels.
  `View::fit(available)` computes one uniform scale + centring origin; input is
  converted back with `View::to_virtual`.
* **Assets**: `resvg 0.45` + `tiny-skia 0.11` rasterise SVG assets at the
  needed display scale (cached at 2× base for crispness); `image 0.25` decodes
  PNG/JPEG.  `egui` texture handles live in `UiEnv.tex`.
* **Stage**: `stage.rs` draws backgrounds, sprites (rotated/flipped/scaled
  quads), text, speech balloons, selection/rotation handles and grid.
* **Painting**: `gfx.rs` provides rectangles, rounded rects, circles, text,
  image quads and clipped painters; egui handles tessellation and GPU upload.

## 4. Audio

* `rodio 0.20` with WAV/MP3 decoding and the default output device for
  playback.  Library sounds, recorded WAVs and UI tap sounds share one
  `AppAudio` instance wrapped in `Rc<RefCell<AppAudio>>`; the engine receives a
  `SharedAppAudio` adaptor implementing `AudioBackend`.
* `cpal 0.16` captures the default input device; `record.rs` accumulates mono
  f32 samples and `audio.rs::encode_wav` writes a standard 16-bit PCM RIFF WAV
  without an encoder dependency.
* If no output device is available, audio methods fail gracefully (playback
  blocks advance as if the sound were missing) rather than panicking.

## 5. Persistence and interchange

* Local store: `$SCRATCHJR_RUST_DATA` or
  `~/Library/Application Support/ScratchJrRust/projects/<id>/metadata.json` +
  `media/{characters,backgrounds,sounds,thumbnails}`.
* `serde_json` handles the original wrapper/data JSON; `zip` handles `.sjr`
  store archives.  Atomic metadata writes (`.tmp` + rename) protect against
  partial writes; autosave and `on_exit` save reduce data-loss risk.
* Library media is never copied into the store; custom media uses friendly
  prefixes (`custom_char_<millis>.png`, `custom_bg_<millis>.png`,
  `rec_<millis>.wav`).

## 6. Assets and licensing

The reference repository is read-only.  Only required assets (blocks,
blockicons, categories, ui, lobby, paint, misc, library media, sounds, fonts)
were copied from `src/app/assets` into `scratchjr-rust/assets`.  Licence and
trademark texts are preserved in `third_party/` and attribution is repeated in
the README.  No original JavaScript is embedded or executed.

## 7. Dependencies

Direct dependencies:

| crate | purpose | why not std/alternative |
| --- | --- | --- |
| `eframe` (features `glow`, `default_fonts`, `x11`, `wayland`) | window, OpenGL context, egui widgets/text input | needed for native GUI |
| `serde_json` | original project JSON and asset metadata | standard, no derive overhead |
| `resvg` + `tiny-skia` | SVG asset rasterisation | original art is SVG; pure-Rust and accurate |
| `image` (`png`, `jpeg`) | decode user/imported raster media and encode paint PNGs | standard Rust raster crate |
| `rodio` (`wav`, `mp3`) | audio output and decoding | original sounds include MP3 |
| `cpal` | microphone capture | cross-platform low-level audio input |
| `zip` (`deflate`) | `.sjr` archives | original format is zip |

`serde` was removed after the model codec settled on explicit `serde_json::Value`
mapping.  No async runtime, no networking, no Electron/WebView.

## 8. Remaining deviations (all documented in FEATURE_INVENTORY)

1. Paint artwork uses SVG with this port's editable vector-layer metadata
   (`sj-vector-layers`) over an embedded raster base; original Paint.js SVG
   files are not byte-compatible, though `.sjr` project JSON/media remains
   compatible.
2. On-canvas text resize handles scale font size; text content/colour/size
   still use the original modal.
3. Script workspace has vertical scroll + clipboard but no panning/zoom.
4. Page previews inside the editor are live; saved project thumbnails are
   generated PNGs.
5. Recorded audio is stored as WAV instead of platform-specific compressed
   formats.
6. The app is macOS desktop-only (mouse/trackpad); multi-touch and mobile
   targets are intentionally out of scope. Apple notarization requires external
   Developer ID credentials not present in this environment; an ad-hoc signed
   `.app` bundle is produced.
