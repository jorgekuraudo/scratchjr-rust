# Original ScratchJr Desktop Architecture

This document records what is actually in the reference checkout at
`../ScratchJr-Desktop` (ScratchJr Desktop 1.3.2, MIT-licensed).  It is the
source-of-truth map used by the Rust port; it intentionally distinguishes the
code that exists in *this* checkout from the iOS/Android editions mentioned in
the original task brief.

## 1. Repository shape

The reference checkout is the **Electron desktop port**, not the Xcode or
Android Studio repository:

```
ScratchJr-Desktop/
├── package.json                 Electron Forge metadata (v1.3.2)
├── forge.config.js              packaging targets
├── LICENSE                      MIT (Copyright 2016 MIT)
├── TRADEMARKS                   ScratchJr trademark notice
├── docs/                        screenshots and a short overview
├── src/
│   ├── main.js                  Electron main process + sql.js project DB
│   ├── electronClient.js        IPC bridge exposed to the renderer
│   ├── app/                     the complete web application + assets
│   │   ├── index.html           splash / first-run / age gate
│   │   ├── home.html            project chooser ("lobby")
│   │   ├── editor.html          project editor
│   │   ├── settings.json        edition and category colours
│   │   ├── assets/              UI, blocks, icons, paint tools, sounds, libs
│   │   ├── samples/             bundled example projects (JSON `*.txt`)
│   │   └── src/
│   │       ├── entry/           index.js, home.js, editor.js, gettingstarted.js
│   │       ├── editor/          ScratchJr.js + blocks/ engine/ ui/
│   │       ├── lobby/           Lobby.js, Home.js, Samples.js
│   │       ├── painteditor/     SVG paint editor (Paint, SVGTools, …)
│   │       ├── iPad/            iOS device abstraction (`IO.js`, `iOS.js`)
│   │       ├── utils/           audio, localisation, DOM helpers
│   │       ├── geom/            geometry helpers
│   │       └── snap/            SVG snapping utilities
│   └── icons/                   native shell icons
```

There is no `editions/free/`, `android/`, `ios/` or full `doc/` developer guide
in this checkout.  The equivalent platform abstraction is the
`window.iOS`/`window.AndroidInterface` interface implemented for Electron by
`src/electronClient.js`, plus `src/app/src/iPad/IO.js` which contains the shared
project import/export logic used by the free edition.

## 2. Process and storage split

`src/main.js` is an Electron main process:

* creates a `BrowserWindow` (+ `BrowserView`) and loads `src/app/index.html`;
* stores projects in a **sql.js (SQLite-in-WASM)** database on disk;
* stores project media as files whose names are content hashes or explicit
  names, read/written through IPC;
* exposes synchronous IPC handlers (`database_query`, `database_stmt`,
  `io_getmedia`, `io_setmedia`, `io_setmedianame`, `io_getfile`,
  `io_setfile`, settings, etc.).

`src/electronClient.js` is the renderer-side implementation: it forwards the
calls to `ipcRenderer` and receives base64 media data.  The web app itself only
talks to the `iOS.*` / `IO.*` abstraction, so the same JS code can run on iPad
(`iOS.js`) and Electron.

SQLite schema created in `main.js`:

| table | purpose |
| --- | --- |
| `PROJECTS` | `ID`, `CTIME`, `MTIME`, `NAME`, `JSON`, `THUMBNAIL`, `OWNER`, `GALLERY`, `DELETED`, `VERSION`, `ALTMD5`, `POS` |
| `USERSHAPES` | user-painted character media (`MD5`, dimensions, scale, version) |
| `USERBKGS` | user-painted background media |
| `PROJECTFILES` | `MD5` → base64 contents for arbitrary media blobs |

Project rows store `JSON` and `THUMBNAIL` as JSON-encoded strings.  The
metadata wrapper (`name`, `version`, `deleted`, `mtime`, `isgift`, `json`,
`thumbnail`, optional `gallery`) is described in `docs/PROJECT_FORMAT.md`.

## 3. Page/navigation assembly

Each HTML page has a small entry module under `src/app/src/entry/`:

* `index.js` — splash/credits, sound permission request, optional first-run age
  question (`AppUsage`), then navigates to the lobby;
* `home.js` — initialises the lobby (`src/lobby/Lobby.js`) which lists projects
  from the database, creates new projects, opens/duplicates/deletes projects,
  imports `.sjr` files and exports projects;
* `editor.js` — boots the editor by calling `ScratchJr` (`src/editor/ScratchJr.js`)
  with the selected project row.

The editor (`ScratchJr.js`) is the central controller.  It owns:

* the `Stage`, current `Page`, `Sprite` objects and the DOM/SVG UI;
* the `Runtime` timer (32 ms interval);
* toolbar actions (grid, fullscreen, background library, text, reset, green
  flag / stop);
* project selection, page thumbnails and page switching;
* undo/redo snapshots;
* autosave (`setInterval`), explicit save on navigation and `beforeunload`;
* character/background libraries and the paint editor.

## 4. Project model

The runtime object graph is:

```
Stage
 ├── pages[] : Page
 │    ├── id, num, background (md5/filename)
 │    ├── textstartat, currentSpriteName
 │    └── sprites[] : Sprite
 │         ├── id, type ("sprite" | "text"), name, md5
 │         ├── stage position x/y, home x/y, angle, scale, defaultScale
 │         ├── flip / homeflip, shown / homeshown, speed
 │         ├── native size w/h/cx/cy, sounds[], scripts[]
 │         └── presentation fields (opacity, speech balloon, DOM node, …)
 └── currentPage
```

The stage is a **480 × 360** logical area with its origin at the top-left.
A sprite's `x`/`y` is its centre on the stage, not its top-left; rotation is
clockwise in degrees.  `wrap()` gives the stage toroidal left/right and
top/bottom wrapping while dragging or moving.

Pages are ordered by their position in `pages`; `num` is the 1-based page
number saved in the data.  `currentPage` is the page id (the original uses
`page 1`, `page 2`, … as ids).  Every new page starts with the default Blue
mascot named **Tic** (151 × 253 SVG, default scale 0.5) at `(240, 180)`.

Sprites and pages are encoded to the original JSON by `Sprite.getData()`,
`Sprite.getSpriteData()`, `Sprite.getTextBoxData()`, `Page.encodePage()` and
`Project.getProject()` (see `docs/PROJECT_FORMAT.md`).

## 5. Project lifecycle and persistence

* **Create**: `Lobby`/`Home` asks for a name, inserts a project row, creates a
  default page (`page 1`) with Tic and opens the editor.
* **Open**: loads row → parses `JSON` → `Stage.load` / `Page` / `Sprite`
  reconstruction → editor.
* **Save**: `Project.save` serialises all pages, requests a stage PNG thumbnail
  (192 × 144), writes media through `ProjectFiles`, then `IO.saveProject`
  updates `JSON`, `THUMBNAIL`, `NAME`, `VERSION`, `DELETED` and `mtime`.
  Autosave runs periodically while editing, plus explicit saves on leaving.
* **Rename / duplicate / delete**: `Lobby` operations on the projects table;
  duplicate copies the serialised project under a new name/id; delete marks
  `deleted = 'YES'` or removes it from the chooser.
* **Import / export `.sjr`**: implemented in `src/app/src/iPad/IO.js`
  (`importSJR`, `zipProject`).  An `.sjr` is a zip with
  `project/data.json` (a metadata wrapper whose `json` field is a parsed
  project object and `thumbnail` is an object) and `project/<category>/<file>`
  entries for backgrounds, characters, sounds and thumbnails.  Library media
  is referenced by its library filename (`Blue.svg`, `Farm.svg`, `pop.mp3`,
  …); user media is stored under a hash/custom filename.

## 6. Programming UI and block representation

`src/app/src/editor/blocks/`:

* `BlockSpecs.js` defines every block (`kind → [kind, icon, shape, argtype,
  default, highlight, min, max, shadow]`), the six category palettes, message
  colours, font colours/sizes and speed names.
* `Block.js` is a DOM/SVG block element: it lays out SVG shape art (`start`,
  `cmd`, `repeat`, `endshort`, `endlong`), icon and argument field, resolves
  snap **docks**, attaches a block below or into a C-block, and handles drag /
  drop / tap.
* `BlockArg.js` builds the argument UI: number field, text field, colour
  message menu (`LetterGet_*` / `LetterSend_*`), speed menu, page picker,
  sound name / recorded-sound index.
* `Menu.js` is the transient dropdown popup.

`Scripts.js` / `ScriptsPane.js` own the workspace canvas, script stacks,
dragging, snapping, deletion, highlight during execution and undo snapshots.
`Palette.js` draws the six category tabs and the block strip for the selected
category, with dynamic entries for recorded sounds, pages and messages.
`Thumbs.js` renders the page strip; `Stage.js` hosts the stage and touch/drag
input; `Library.js` is the character/background chooser; `Record.js` is the
sound recorder dialog and `UI.js` contains shared widgets/animations.

Visual assets are read from `src/app/assets/`:

* `blocks/` — SVG block shapes (`start`, `yellowCmd`, `blueCmd`, `looks`,
  `sounds`, `flow`, `endshort`, `endlong`, `repeat`, plus `eh/*` highlighted
  variants and `shadow*` shadows);
* `blockicons/` — per-block icon SVGs and the six `LetterGet_*` /
  `LetterSend_*` message icons;
* `categories/` — on/off category tab art;
* `ui/` — toolbar icons, stage frame, backgrounds, go/stop, grid, etc.;
* `lobby/`, `paint/`, `misc/`, `undo/`, `fonts/` — chooser, paint editor,
  text/number fields, undo buttons and Verdana fonts;
* `lib/` — character/background SVG library and sound library (`pop.mp3`, …).

## 7. Runtime and block execution

`src/app/src/editor/engine/`:

### Runtime (`Runtime.js`)

* `beginTimer()` installs `setInterval(tickTask, 32)` — the engine step is
  **32 ms**.
* `tickTask()` drops dead threads, then calls `step(i)` for each active thread.
* `step(n)` loops on one thread until it yields: it decrements `waitTimer` and
  returns while positive, calls `runPrim()` for the current block, returns when
  a primitive sets `Runtime.yield`, and otherwise keeps walking the thread.
  This is cooperative concurrency: each tick advances every runnable thread
  until that thread waits, yields or finishes.
* `restartThread(spr, block, active)` starts a script, or stops/restarts an
  existing thread for the same hat block.  `ontouch` monitors are special: they
  are not interrupted or duplicated.
* `stopThreadBlock`, `stopThreadSprite`, `stopThreads`, `removeRunScript`
  implement cancellation.  `Thread.stop(stopSprite)` calls `endPrim()` so a
  partially completed movement/rotation is committed when interrupted.

### Thread (`Thread.js`)

Holds the sprite, the stack of blocks to execute, `waitTimer`, loop counters,
movement vector/distance and highlight state.  `Thread.duplicate()` is used for
undo/cancel bookkeeping.  A C-shaped `repeat` pushes its body onto the stack
and keeps an iteration count; `forever` loops back to the start of the script.

### Primitives (`Prims.js`)

`Prims.table` maps block kinds to handlers.  The important semantics:

| handler | behaviour |
| --- | --- |
| `Ignore` | hat blocks (`onflag`, `onclick`, `onmessage`) do nothing when reached; advance immediately |
| `Done` / `EndStack` | end of script; `endstack` waits `tinterval * 10` ticks |
| `OnTouch` | monitor loop: when another visible sprite is touched, run the rest of the strip, then return to monitoring |
| `Repeat` | pushes the body and loops `max(1, n)` times; `repeat 0` still runs once |
| `Forever` | jumps back to the beginning of the script |
| `Message` | starts every matching `onmessage` receiver, waits until receiver threads finish (plus a 2-tick tail), then continues |
| `Forward/Back/Up/Down` | moves 24 px per unit along the stage in 2×speed px steps (with wrap; Back flips the sprite) |
| `Hop` | 11-step vertical animation from `Prims.hopList` (`-48 … 48`), scaled by the hop amount, clamped to the status bar |
| `Left/Right` | rotates 30° per unit at 4×speed° per tick, snapping to a 30° multiple first |
| `Home` | restores home position, angle, scale, shown and flip |
| `Show/Hide` | fades opacity at speed/15 per step every other tick; `shown` changes immediately |
| `Grow/Shrink/Same` | changes scale toward default-relative target over timed steps; `same` resets to `defaultScale` |
| `SetSpeed` | sets `speed = 2^arg` (`speed0/1/2` → 1/2/4) |
| `Wait` | sets `waitTimer = round(n * 3.125)` ticks (a tenth-of-a-second unit) |
| `Say` | shows a speech balloon for at least 30 ticks, longer for longer text (~7–8 chars/s) |
| `PlaySnd` / `PlayUserSnd` | starts audio and waits until the sound finishes |
| `StopMine` | stops other running scripts of the same sprite |
| `StopAll` | stops every thread (global stop button) |
| `GotoPage` | after a 2-tick delay stops scripts, switches to the 1-based page, resets sprites and auto-starts the new page's `onflag`/`ontouch` scripts |
| `ChangeSize` | used by grow/shrink animation, clamped to legal scale bounds |

Speed factors use `Math.pow(2, 2 - Math.floor(speed / 2))`, and distance uses
`speed` stage pixels per 32 ms tick.  Coordinate movement ends with the exact
remaining distance and then wraps.  `Sprite.goHome()` restores `homex/homey`,
`homeflip`, `homescale`, `homeshown`.

### Touch and click

`Stage.js` converts pointer/touch positions to stage coordinates and handles
sprite dragging, tapping a sprite (starts `onclick` scripts and ensures all
`ontouch` monitors run), and bump detection between visible sprites.  The
original collision test (`Sprite.touchingAny`) uses a 1.5× effect box and a
pixel-alpha stamp; the Rust port documents its geometric approximation in
`docs/FEATURE_INVENTORY.md`.

## 8. Paint editor, library and audio

* `painteditor/` is an SVG vector editor (`Paint.js`, `SVGTools.js`,
  `SVGImage.js`, `Path.js`, `Layer.js`, `PaintAction.js`, `PaintUndo.js`,
  `Transform.js`, `Camera.js`, `Ghost.js`).  It supports brush, eraser, fill
  bucket, shapes, stamps, colour palette/eyedropper, camera/crop, rotate, flip,
  duplicate and undo/redo.  Custom characters are stored as SVG media; custom
  backgrounds as PNG/SVG media.
* `Library.js` loads `assets/lib/` and `media.json`; backgrounds are chosen as
  page media, characters are added to the current page.
* `utils/ScratchAudio.js` and `Sound.js` handle sound-library playback,
  recorded sound playback, audio decoding and the on-screen record dialog
  (`Record.js`, 30-second limit, `usermsounds` list per sprite, maximum six
  recorded sounds per character).

## 9. Platform integration

* **Electron**: `main.js` + `electronClient.js` (sql.js DB, file media via
  IPC, menu, save on window close).
* **iPad/iOS abstraction**: `src/app/src/iPad/{IO,iOS}.js` implements the
  same `iOS.*` methods against native iOS media and database APIs.  The
  import/export `.sjr` logic is shared here.
* **Android**: the checkout has no Android project or `AndroidInterface`
  implementation; the JS guards for `isAndroid` exist in utility code.
* **Editions**: `src/app/settings.json` and `BlockSpecs.js` switch some
  behaviour for the `PBS` edition; this checkout is otherwise the free
  desktop edition.

## 10. Licensing and attribution

`LICENSE` is the BSD-3-Clause text (Copyright 2016, Massachusetts Institute of
Technology) while `package.json` declares `"license": "MIT"`; `TRADEMARKS`
states the ScratchJr trademark policy.  Both notices are preserved in the Rust
port's `third_party/` folder.  The Rust port
keeps copies in `third_party/` and reuses the original artwork/audio assets
under `assets/` with attribution.  Original application source was used only as
a read-only behavioural and visual reference.