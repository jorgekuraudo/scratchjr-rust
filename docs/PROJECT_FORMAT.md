# ScratchJr Project Format and Rust Persistence

The Rust port reads and writes the original ScratchJr project JSON shape and
can import/export original `.sjr` archives.  This document specifies both the
interchange format and the local on-disk layout used by the desktop app.

## 1. Metadata wrapper

The original database row and the `.sjr` `project/data.json` both use a
metadata wrapper around the project payload:

```json
{
  "name": "Project 1",
  "version": "iOSv01",
  "deleted": "NO",
  "mtime": "1766000000000",
  "gallery": null,
  "isgift": "0",
  "thumbnail": { "pagecount": 2, "md5": "ab12…" },
  "json": { "...project data..." }
}
```

Field notes:

| field | meaning |
| --- | --- |
| `name` | display name in the lobby |
| `version` | format version; ScratchJr free edition uses `"iOSv01"`. Unknown versions are rejected on `.sjr` import. |
| `deleted` | `"NO"` for live projects; original DB soft-deletes with `"YES"`. |
| `mtime` | modification timestamp as a string (seconds in this port). |
| `gallery`, `isgift` | optional gallery/gift markers preserved when present. |
| `thumbnail` | `{ "pagecount": N, "md5": "…" }`; Rust refreshes `pagecount` on every save. |
| `json` | **project data object** in exported `.sjr` and in this port's `metadata.json`. The original SQLite table stores it as a JSON *string*; both string and object forms are accepted by the reader. |

`Project::from_wrapper` / `Project::to_wrapper_json` implement this codec in
`src/model.rs`.  The original encoder is `Project.getProject`,
`Project.encodePage`, `Project.encodeSprite`, `Project.encodeStrip` and
`IO.zipProject`/`IO.saveProject`.

## 2. Project data (`json` payload)

```json
{
  "pages": ["page 1", "page 2"],
  "currentPage": "page 1",
  "page 1": {
    "textstartat": 36,
    "num": 1,
    "md5": "Farm.svg",
    "sprites": ["Tic 1", "Cat 1", "Text 1"],
    "layers": ["Tic 1", "Cat 1", "Text 1"],
    "lastSprite": "Tic 1",
    "Tic 1": { "...sprite..." },
    "Cat 1": { "...sprite..." },
    "Text 1": { "...text sprite..." }
  },
  "page 2": { "...": "..." }
}
```

* `pages` is the ordered list of page ids; each id is also a property name in
  the project object holding the page record.  Page ids are `"page N"` strings
  in the free edition; the Rust model preserves imported ids and generates
  unique `page N` ids.
* `currentPage` selects the active page id; `current_page_index()` falls back
  to index 0 if missing.
* Page fields:
  * `md5` — background filename (`Farm.svg`, or a project media filename).
  * `num` — 1-based page number renumbered sequentially.
  * `textstartat` — y coordinate where the next text box is placed (default
    `36`).
  * `sprites`, `layers` — ordered sprite ids.  The Rust encoder writes the
    same order for both.  Unknown ids found in `layers` but not `sprites` are
    appended in `from_json` so no sprite data is lost.
  * `lastSprite` — selected character.  The original encoder points this to
    the first character when the selected sprite is a text box; exported data
    never selects a text box.
* The Rust parser ignores unknown page/sprite properties but preserves all
  known fields.

## 3. Sprite records

### 3.1 Character (`type: "sprite"`)

```json
{
  "shown": true,
  "type": "sprite",
  "md5": "Blue.svg",
  "id": "Tic 1",
  "flip": false,
  "name": "Tic",
  "angle": 0,
  "scale": 0.5,
  "speed": 2,
  "defaultScale": 0.5,
  "sounds": ["pop.mp3"],
  "xcoor": 240,
  "ycoor": 180,
  "cx": 75,
  "cy": 126,
  "w": 151,
  "h": 253,
  "homex": 240,
  "homey": 180,
  "homescale": 0.5,
  "homeshown": true,
  "homeflip": false,
  "scripts": [
    ["onflag", "null", 40, 40],
    ["repeat", 4, 80, 20, [
      ["forward", 1, 50, 10],
      ["grow", 2, 50, 10]
    ]],
    ["say", "hello", 40, 40]
  ]
}
```

| field | runtime meaning |
| --- | --- |
| `xcoor`, `ycoor` | centre position on the 480×360 stage (`240,180` default). |
| `homex`, `homey` | home position restored by `home` and green flag reset. |
| `angle` | clockwise degrees; `right`/`left` add/remove 30 per unit. |
| `scale` / `homescale` / `defaultScale` | current, home and base scale. New Tic defaults to `0.5` (151×253 art renders about 75×126). |
| `flip` / `homeflip` | horizontal mirror; `forward` sets false, `back` sets true. |
| `shown` / `homeshown` | visibility; opacity is derived from `shown` at load time. |
| `speed` | ticks factor; `setspeed` sets `2^arg` (1, 2, 4). |
| `w`, `h`, `cx`, `cy` | native raster dimensions and anchor; `cx/cy` default to rounded half-size. |
| `sounds` | ordered sound filenames/indices. A new character gets `["pop.mp3"]`; recorded sounds are appended (max 6 in the editor UI). |
| `scripts` | top-level scripts, each an array of serialised blocks (see below). |

### 3.2 Text box (`type: "text"`)

```json
{
  "shown": true,
  "type": "text",
  "id": "Text 1",
  "speed": 2,
  "w": 0,
  "h": 48,
  "xcoor": 240,
  "ycoor": 36,
  "homex": 240,
  "homey": 36,
  "cx": 0,
  "cy": 21.6,
  "str": "Hello",
  "color": "#1b2a34",
  "fontsize": 36
}
```

Text boxes have no `md5`, `scale`, `flip`, `angle`, `sounds`, `scripts`, and
their `name` is derived from the id on decode (`"Text"` for `"Text 1"`).  The
Rust model keeps `name`, `scale` and presentation fields in memory too; they
are not serialised for text boxes, matching the original `getTextBoxData()`.
`str`, `color` and `fontsize` round-trip exactly.

## 4. Script / block encoding

Each top-level script is an array of block entries:

```json
[blocktype, arg, dx, dy]
```

* `blocktype` — block name (`onflag`, `forward`, `repeat`, …).
* `arg` — `null`, number, or string.  Argument-less blocks encode as `"null"`.
  Empty string arguments also encode as `"null"` (original `encodeStrip`
  behaviour); `0` stays numeric `0`.
* `dx`, `dy` — the block's top-left offset inside the scripts workspace in
  virtual pixels (rounded on save).
* For `repeat` the entry has a fifth element: an array of block entries for
  the C-block body.  Nesting repeats recursively is supported.
* Caret/debug blocks (`caretstart`, `caretend`, `caretcmd`) are ignored by the
  original encoder; `caretrepeat` decodes as `repeat`.  The Rust port never
  creates caret blocks in its editor, decodes `caretrepeat` as `repeat`, and
  the engine treats imported caret entries as no-ops.  If an imported script
  contains caret entries they are preserved in the model and re-encoded; this
  is harmless because they never execute.

All 28 real free-edition blocks and their argument types are listed in
`docs/BLOCK_LANGUAGE.md`.

## 5. `.sjr` archive format

An `.sjr` file is a zip archive in **store** (or deflate, accepted on import)
format:

```
project/
├── data.json                    metadata wrapper (json/thumbnail as objects)
├── characters/<filename>        character SVG/PNG media
├── backgrounds/<filename>       background PNG/SVG media
├── sounds/<filename>            sound files and recorded WAVs
└── thumbnails/<filename>        optional project thumbnails
```

* **Export** (`AppStore::export_sjr_bytes` / `export_sjr_file`):
  * loads the saved project and serialises `to_wrapper_json()`;
  * walks all pages and sprites and collects unique backgrounds, character
    media, sounds and the optional thumbnail `md5`;
  * resolves each filename first from project media
    (`projects/<id>/media/<category>/<filename>`) and then from the bundled
    asset library;
  * silently omits library files only when they are still resolvable; any
    unresolved file is reported in `ExportReport.missing`, not dropped
    silently.
  * Entries are written as `project/data.json`,
    `project/characters/<file>`, etc.
* **Import** (`import_sjr_bytes`):
  * detects zip by the `PK` magic; otherwise treats the input as wrapper JSON
    or bare project data JSON (the bundled `samples/*.txt` arrays are accepted
    and the first element is imported);
  * reads `project/data.json`, checks `version` (`iOSv01`), writes non-library
    media into the new project's media directories, applies a unique project
    name and saves the project.
  * File names are validated (`safe_media_name`) so archives cannot escape the
    project directory.
* **Compatibility notes / deviations**:
  * Thumbnails are optional and this port does not generate a PNG thumbnail of
    the stage; `thumbnail.md5` is preserved from imported data and exported
    only when that media exists.  Lobby previews are rendered live from the
    first page.
  * The original packages library media only when `collectLibraryAssets` is
    enabled; the Rust exporter packs every referenced asset (library or custom)
    so exported archives are self-contained.  Importers skip library assets that
    already exist in the bundle, matching the original iOS import.
  * `json` is stored as an object in exported `data.json`; the original
    desktop database stores the same field as a JSON string.  The Rust reader
    accepts both, and `metadata.json` keeps the object form.

## 6. Local storage layout

Default data directory on macOS:

```
~/Library/Application Support/ScratchJrRust/
└── projects/
    └── <project-id>/
        ├── metadata.json          metadata wrapper (atomic write via .tmp rename)
        └── media/
            ├── characters/        e.g. custom_char_1766000000000.png
            ├── backgrounds/       e.g. custom_bg_1766000000000.png
            ├── sounds/            e.g. rec_1766000000000.wav
            └── thumbnails/        optional imported thumbnails
```

* Override the data root with `SCRATCHJR_RUST_DATA=/path`.
* Project ids are `p<millis>` (with a numeric suffix on collision).
* Writes go to `metadata.json.tmp` then rename for crash safety.
* `mtime` is updated on every save; the lobby sorts by newest first.
* Project media filenames are resolved from the project directory first; bundled
  library names (`Blue.svg`, `Farm.svg`, `pop.mp3`, …) resolve read-only from
  the Rust project's `assets/` tree.
* Duplicating a project copies the whole project folder including media.
  Deleting removes the project folder.  Renaming changes metadata without
  touching project JSON.

## 7. Sample requests and error handling

* Importing invalid JSON reports the parse error; a zip without
  `project/data.json` is rejected.
* Unsupported `version` values are rejected rather than silently loading.
* Missing sound files make playback blocks advance immediately (matching the
  original `missing` fallback); missing character/background art renders a
  neutral placeholder in the UI.
* Save errors (permissions, full disk) are shown in a modal or notice instead
  of being ignored; autosave retries on the next dirty edit.