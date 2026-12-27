# ScratchJr Rust Port — Full Parity Audit

Date: 2026-12-19
Scope: every screen and feature of the Rust desktop port compared against the official
ScratchJr Desktop source in `/Users/jorge/Documents/scratchjr/ScratchJr-Desktop`.
This is an audit only — no fixes have been applied.

Reference used: official HTML/CSS/JS under `src/app/`, including
`css/start.css`, `css/lobby.css`, `css/thumbs.css`, `css/editor.css`,
`css/editorstage.css`, `css/editorleftpanel.css`, `css/editormodal.css`,
`css/librarymodal.css`, `css/paintlook.css`, `css/font.css`, and the JS in
`src/app/src/entry/`, `src/app/src/lobby/`, `src/app/src/editor/`, and
`src/app/src/painteditor/`.

Severity legend:
- **P0** — whole screen/flow missing or fundamentally different.
- **P1** — clearly visible or clearly behavioral deviation from the official app.
- **P2** — small geometry, polish, or edge-case deviation.

---

## 1. Startup, Splash, and Start Screen

### 1.1 [P0] Splash screen is visually a different screen
Official first-run screen (`index.html`, `start.css`, `src/entry/index.js`):
- Full-screen background `#35A8E0` blue, not cream.
- `rays.png` layer spinning (`spinme`, 8 s linear, 0° → 36°) starting 250 ms in.
- Credits artwork: `bottom.png` full width / 400 px high at the bottom, plus
  `creditsText.png` full width / 350 px high near the bottom.
- Three large Funky characters: purple at top 7%/left 15% (1024 px wide box),
  red at top −18%/left 65% (1024 px wide, z-index 2), blue at top 46%/left 87%
  (1024 px wide, z-index 21).
- **No ScratchJr wordmark/logo during the first-run splash.**
- Duration is 3000 ms and it is not click-skippable.

Port (`src/app/lobby.rs::draw_splash`, `ui()`):
- Cream background (`CREAM`), logo large in the center, three small ~250 px
  Funky figures placed near the bottom, no `bottom.png`, `creditsText.png`
  drawn tiny at 400×44, no ray rotation, no red background placement.
- Ends at 2700 ms and can be skipped by clicking/releasing after 450 ms.

### 1.2 [P0] Missing official Start / landing screen after splash
Official `indexLoadStart()` shows a full blue-rays landing screen with only:
- `startcode` house button at top 65%/left 24% (17% × 22%, min 150 px),
  `houseOn.svg` / pressed `houseOff.svg` → opens Home.
- `gettings` help button at top 65%/left 59% (17% × 22%, min 150 px),
  `helpOn.svg` / pressed `helpOff.svg` → opens Getting Started tutorial.
- Gear button at top 10 px/right 25 px, 60×60, `gearOff.svg` → opens Settings.
- On the first start after answering usage, `catface`/`jrlogo` are also briefly
  enabled by `indexLoadStart(true)`.

Port goes directly from splash/usage into the Home lobby; there is no landing
screen and no Help/tutorial entry point from it.

### 1.3 [P1] Lobby logo does not return to Start
Official `Lobby.js` binds `#logotab` to `index.html?back=true`, returning to the
blue start/landing screen. The port draws the logo but has no hit handler
(`src/app/lobby.rs::draw_chrome`; no `logo_rect` in the lobby).

### 1.4 [P0] Missing Getting Started video tutorial
Official `gettingstarted.html`: full-screen `.tutorial` overlay with a video
element and a close button (`#closeHelp`), opened by the start-screen help icon
and by the Samples tab header play graphic.
Port has no tutorial screen or video overlay at all.

### 1.5 [P1] Usage prompt is visually different
Official (`indexLoadUsage`, `start.css`):
- Same `#35A8E0` blue rays background with `bottom.png` credits ground still
  visible; Funky characters hidden.
- `usageQuestion`: white, 5em (~65 px) weight 500, centered, width 60%/top 15%,
  text shadow `1px 1px 4px #333`.
- Three large standalone SVG icons laid out in 3 columns:
  school x=17%, home x=42%, other x=67%; all top 45%, width 17%, height 30%.
  Labels `#999999`, 2em, centered below icons.
- “Don’t ask again” link: x=25%, width 50%, top 90%, `#35A8E0` text, 1.8em,
  no card.

Port (`ui_usage`): cream background, logo, 32 px dark-brown question text, and
three white rounded bordered cards in a 2×2 grid with small 80×54 icons and
26 px dark labels; “Don’t ask again” is another bordered card. None of the
official geometry, colors, type scale, or asset presentation matches.

---

## 2. Global Typography, Dialogs, and Localization

### 2.1 [P1] Wrong fonts across the application
Official `font.css` / `Settings`:
- Roboto 400/500/700 for lobby, Settings, Guide, editor chrome/labels, library,
  paint, and block help balloons.
- Verdana for block arguments / block text and errors.
- Helvetica **bold** for text sprites.
- Paint name field: Verdana 20 px normal; inline text editor: Helvetica bold.

Port (`src/app/gfx.rs::font_family`, `src/app/mod.rs`) only ever loads
Verdana regular/bold for every piece of UI text. Every screen using Roboto is
rendered in Verdana, with narrower/wider metrics and different weight.

### 2.2 [P1] Text sprites are drawn in the wrong typeface and weight
`src/app/stage.rs::draw_text_sprite` calls `gfx::text_wrapped(..., false, ...)`
(non-bold Verdana). Official `p.textsprite` is `Helvetica`, `font-weight:bold`;
the official canvas measurement uses
`bold ${fontsize}px Helvetica`(`Sprite.recalculateText`). Text therefore changes
weight/font after leaving the inline editor (the editor uses bold).

### 2.3 [P1] Guide strings leak raw HTML entities
`src/app/lobby.rs::strip_html` only decodes a handful of entities. English guide
text contains others, e.g. `&aacute;` in
`ABOUT_WHO_CREATED_DESCRIPTION` (“Paula Bont&aacute;”) renders literally.
Official HTML renders the character normally.

### 2.4 [P1] Many non-lobby strings are hard-coded English
Editor/library/paint/recording strings such as `"Choose a Character"`,
`"Choose a Background"`, `"New Project"`, `"Name your new project:"`,
`"Delete character?"`, `"Delete project?"`, paint notices, recording labels,
etc. are literal English strings. Official localizes its UI through
`Localization.localize(...)`; the port's language switch only affects strings
that go through `self.t(...)`.

### 2.5 [P2] Custom modal styling is not from the reference app
The port's custom-painted dialogs (blue header, rounded cream panel) are an
invented style. Official app does not use generic confirmation/name dialogs
here:
- New project: official creates and opens immediately, no dialog.
- Project delete: official long-press red X deletes immediately, no dialog.
- Editor rename/info was intentionally removed by request; note that the
  official reference does include the yellow-corner project info popup
  (`#projectinfo` / `#infobox`), so its absence is a deliberate deviation.
- Recording uses the official reference's own modal, not the port's dialog
  style (see section 14).

---

## 3. Lobby Chrome (all tabs)

### 3.1 [P1] Background gradient missing
Official `div.frame`: `#E8E3CA` with a white 70% overlay gradient from top to
90% height, fading to transparent at the bottom. Port fills a nearly uniform
`#EEEADB`/`CREAM` with a small white top band; the bottom of official screens is
visibly warmer/darker.

### 3.2 [P1] Tab separators and active states differ
- Official `ul.topbar-nav` uses `border-right: 1px solid #ADACA6` **plus**
  inserted 1 px white `<div>` separators between tabs. Reference tabs use white
  borders, not dark separators at every boundary. Port draws only dark 1 px
  lines at x = 246, 370, 494, 795, 893, 919.
- Official active Home/Help tabs are flat `#F9A737` / `#35A8E0`, height
  10.81vh = 83 px (extends 3 px below the bar). Port uses height 79 px and adds
  a translucent white 22 px top band that is not in the original.
- Settings/Guide active tab: official background is a white-to-transparent
  vertical gradient over the full `li` box (x 782–905 / 906–1029, width 123 px).
  Port draws a 95 px-wide box at x 796/920 with a hard 28 px light band.
- Official gear and book icons are 12.63vh × 10.03vh = 97 × 77 px. Port draws
  them 82 × 77 px, so both are 15 px too narrow and shifted inward.

### 3.3 [P1] Lobby scrollbars should be hidden
Official lobby and guide content hide scrollbars
(`::-webkit-scrollbar { width: 0 }`). Port draws a visible, draggable grey
scrollbar on Home and Guide whenever content overflows (`src/app/lobby.rs`
around `ui_home` / `ui_guide`).

---

## 4. Home / My Projects

### 4.1 [P0] Non-original selected-project action bar and ellipsis menu
Official Home has no persistent selection UI at all: tapping a project opens it;
holding a tile for 500 ms reveals the red X (`closeit.svg`) on that tile, and
clicking the X deletes the project immediately. There is no Rename, Duplicate,
Delete action bar, no per-tile “…” button, no rename dialog, and no delete
confirmation.

Port adds:
- Clicking the “…” on any project selects it and exposes `Rename / Duplicate /
  Delete` buttons in the orange title band (`top_button_rects`, lines ~787–798).
- A rename modal, duplicate action, delete confirmation modal, and toasts.
- Non-original hover/selected borders around tiles and the “…” bubble.

This is one of the largest behavioral deviations remaining on Home.

### 4.2 [P1] New Project opens a naming modal instead of creating directly
Official `Home.createNewProject()` auto-names the project using localized
`NEW_PROJECT_PREFIX` + next available integer and navigates straight to the
editor (`editor.html?pmd5=...&mode=edit`). No name prompt is shown.

Port opens `LobbyModal::Name` with title `"New Project"` and hint
`"Name your new project:"`; only after OK does it create the project.

### 4.3 [P1] Projects are sorted by modified time, not creation time
Official query orders by `ctime desc` (`Home.displayYourProjects`, SQL
`order: 'ctime desc'`). Editing a project does not move it on Home.

Port's `AppStore::list_projects()` sorts by `mtime` descending
(`src/storage.rs:556`), so editing a project moves it to the front of the grid.

### 4.4 [P1] Long-press timing differs slightly
Official hold timer is 500 ms (`setTimeout(repeat, 500)`), and movement >20 px
cancels the hold/click. Port uses 450 ms (`ui_home`, line ~603). Low impact but
worth aligning.

### 4.5 [P2] Project tile geometry offsets
Official CSS (`thumbs.css`):
- Frame is 222 × 165 px at the tile origin (port matches).
- `<img>` preview is `left: 5px; top: 14px; width: 192px; height: 144px`
  → x = tile.x + 5, y = tile.y + 14.
- `.projecttitle` starts directly below the frame (frame height 165) and the
  `h4` is 13 px bold, centered.

Port `preview_rect` uses `x + 15, y + 10.5` (10 px right, 3.5 px up), and the
title is centered at `tile.y + 181` (~8.5 px lower than official). INK color
(`#355E7C`) matches.

### 4.6 [P2] Gift ribbons missing
Official `addProjectLink` draws `.share`, `.ribbonHorizontal`, `.ribbonVertical`
for projects where `isgift != '0'`. Port has no gift decoration path.

### 4.7 [P2] Toast messages are non-original
Port shows toasts such as “Project deleted”, “Created …”, “Renamed to …”.
Official shows no toast for these actions.

---

## 5. Samples

### 5.1 [P0] Samples header and tutorial launch are missing
Official Samples screen (`home.html` + `lobby.css`):
- First blue band: title `QUICK_INTRO` (“Quick Intro to ScratchJr”), 45 px high,
  shadow `#0F86B5`.
- Second blue `blueband` beneath it: white subtitle `SAMPLE_PROJECTS`, 1 px white
  top border, `#ADACA6` bottom border.
- Below that: centered `movielaunch.svg` play graphic, width 39vh = 300 px,
  height 19.5vh = 150 px, margin-bottom 1.3vh = 10 px; clicking opens
  `window.openGettingStarted()` / video tutorial.

Port `ui_samples` draws only one band labeled “Sample Projects”, has no Quick
Intro band, no blue subtitle band, and no play graphic or tutorial link.

### 5.2 [P1] Samples layout is positioned and sized wrong
Official `.htmlcontents.help .samples`:
- top: 37% of content area (roughly y ≈ 330–350 px), left 3.6% (x ≈ 37 px),
  after the header/tutorial graphic, with padding-top 10 px.
- Tiles: width 23.2% of 1024 ≈ 237.6 px, height 46.7% of samples region
  (~199 px); absolute positions x = 0%, 23.2%, 46.4%, 68.6% of samples container
  (≈ 37, 275, 512, 750 px) + row 1 at top 0%, row 2 at top 28vh = 215 px.
- `.thumb` is 84.8% × 78% of the tile (~201.5 × 155.5 px), centered; wood frame
  drawn twice (`woodframe.svg` full and at 89% size), each tile rotated slightly
  via `pos0..pos7` (`-1deg`, `0.5deg`, `-0.7deg`, `0.2deg`, `-1deg`, `0.6deg`,
  `-0.3deg`, `1deg`).
- Title `<p>` comes **after** the thumbnail in DOM: single-line bold
  2.5vh = 19.2 px, `#C18134`, `text-overflow: ellipsis`, margin 5 px auto.

Port tiles start at x = 62 + col×222, y = 148 + row×245, title drawn **above**
the frame at 17 px, frame fixed 192 × 154, image 174 × 132 (slightly wrong
aspect ratio), no rotation, and an invented blue hover outline.

### 5.3 [P0] Samples open as editable imported copies instead of look/read-only mode
Official `Samples.js` opens `editor.html?pmd5=...&mode=look` (or
`mode=storyStarter` if `window.Settings.useStoryStarters` is truthy; it is not
defined in the reference entry files, so practice is `mode=look`). This enters
the read-only/look presentation of the sample and does not add it to the user's
Home project list. In look mode, `isEditable()` is false and editing entry points
(sprite drags/palette/etc.) are gated off accordingly.

Port `ui_samples` calls `env.store.import_file(...)` to duplicate the sample
into the user's projects, switches to Home, and opens it as a normal editable
project. Opening samples permanently adds duplicate projects to My Projects.

### 5.4 [P1] Sample count/order matches, but header label source wrong
`assets/media.json` correctly lists the official 8 samples in order. However
the port maps the first band to `SAMPLE_PROJECTS` instead of `QUICK_INTRO`, and
the subtitle `SAMPLE_PROJECTS` band is absent. Sample names themselves are
localized correctly via `SAMPLE_<name>` keys and sample text keys are localized
on import (`src/storage.rs`), so those parts are fine.

---

## 6. Settings (Language)

### 6.1 [P1] Button size, column layout, typography, and checkmark differ
Official (`htmlcontents.settings`, `languagebuttons`, `localizationselect`):
- Content width 87.89vw = 900 px centered, top padding 14.5vh = 111 px plus
  margin 2.6vh = 20 px.
- `h1.localizationtitle`: Roboto 34.6 px (`4.5vh`), `#f5a322`, centered.
- `languagebuttons`: width 90% centered, margin-top 30.7 px.
- Each button: width 23vw = 235.5 px, height 47pt = 62.7 px,
  margin-left 3vw = 30.7 px, margin-bottom 2vw = 20.5 px, `border-radius: 15px`,
  background `#35A8E0`, color white, **font-size 34.5 px normal weight**.
- Selected: `#F9A737` with a 45 × 45 px checkmark positioned at top −22.5 px,
  right −22.5 px (half outside the button).
- Background gradient: bottom half transparent → top half
  `rgba(255,255,255,0.2)`.
- 12 locales — port list matches (confirmed).

Port:
- Buttons are ~280 × 48 px at x = 68/372/676, font 23 px bold, rounded 14 px,
  with a stronger invented top-half highlight (~36 alpha).
- Checkmark is ~36 px and mostly inside the button.

---

## 7. Guide (About / Interface / Paint / Blocks)

### 7.1 [P0] Guide pages are plain text instead of the official illustrated/interactive pages
Official `inapp/about.html`:
- Rich illustrated About page with headings, ScratchJr logo/media, project
  sections, and the full long supporter/credits list at the bottom.

Official `inapp/interface.html`:
- Annotated editor screenshot with 16 numbered clickable hotspots; clicking a
  number updates a description panel with that item's title and text.
- Includes `PROJECT_INFO` hotspot (`#projectinfo` exists in the reference app).

Official `inapp/paint.html`:
- Annotated paint-editor screenshot with 13 numbered clickable hotspots and
  description panel.

Official `inapp/blocks.html`:
- Styled block reference with headings per category and actual block artwork
  images beside each block name/description.

Port `ui_guide` / `guide_sections`:
- Renders every tab as text paragraphs only; no screenshots, no play/annotated
  images, no clickable hotspots, no block artwork, no About credits list.
- Blocks tab packs each category into one dense paragraph joined with `•`.
- About halts after the supporter paragraph; official long list of Kickstarter
  supporter names and other credits in `about.html` is missing.
- Interface guide still lists **Project Info**, a feature removed from the port,
  so the guide describes a control the user cannot use.

### 7.2 [P1] Guide footer is severely broken visually
Official `#footer`:
- fixed bottom, full width, height 10.4vh = 79.9 px (y ≈ 688–768 px),
  background `#E8E3CA`, 1 px `#ADACA6` top and bottom borders.
- Four tabs each 25vw = 256 px wide, height 10.15vh = 78 px; active tab has a
  top-to-bottom white gradient background and is shifted up ~1 px.
- Icon inside `.tab > div`: 8.3vh × 8.3vh = 64 × 64 px with 5 px margin/left.
- Label is a separate `span`: 2.34vh = 18 px, 100 px wide, positioned relative
  to the icon, not baked into a stretched background image.

Port `draw_guide_footer`:
- Draws the entire `aboutOn.svg`/`off.svg` etc. into a 256 × 94 px rectangle at
  y = 674 (14 px too high, 15 px too tall), stretching square icons to 256×94
  and cropping/oversizing them; footer background is drawn at y 670, height 98.
- No separate labels/typography; active gradient is not reproduced.

### 7.3 [P1] Guide scrollbar visible; scrolling behavior simplified
Official guide content scrolls inside `.scrolled` with hidden scrollbars
(`-webkit-scrollbar` width 0). Port draws a visible scrollbar (`ui_guide`) and
does not use the official `.scrolled` height/top region (10.42vh top, 79.18vh
height).

---

## 8. Editor Chrome, Stage, Toolbar, and Grid

### 8.1 [P0] Fullscreen button does not implement Presentation Mode
Official `UI.enterFullScreen` / `ScratchJr.inFullscreen`:
- Hides top section, palette, scripts, logo, project info, sprite panel and page
  controls; makes the stage black full-screen, scales/centers the 480×360 stage
  to the viewport, shows previous/next page arrows and the top-right Go/Stop
  control, and hides editing toolbars (`displayStatus('none')`).
- Exit restores editor chrome and calls `setStageScaleAndPosition(scaleMultiplier,
  46, 74)`.

Port:
- Fullscreen button only flips `self.fullscreen`, changes the icon
  (`fullOff2.svg` ↔ `fullOn2.svg`), and sends a native window Fullscreen
  viewport command (`editor.rs` ~2140). The editor chrome stays visible and the
  stage is not repositioned/scaled; no presentation-mode navigation controls.

### 8.2 [P1] Grid toggle icon is inverted and grid overlay is incomplete
Official `Grid.js` / `editorstage.css`:
- Grid lines: `#B3B3B3` at 0.5 opacity, every 24 px across 482 × 362.
- Row numbers `1..20` below the stage; column numbers `15..1` left of the stage.
- Blue translucent cursor square (`#6a99c1` with alpha) and x/y coordinate
  circles tracking the selected sprite.
- Button state CSS: hidden grid → class `off` → background `gridOn.svg`;
  visible grid → class `on` → background `gridOff.svg` (icon means the action,
  “turn grid on/off”).

Port (`stage.rs::draw_stage`, `editor.rs` toolbar):
- Lines are blue-tinted `rgba(60,130,180,70)` inside 480 × 360 only; no numbers,
  no cursor, no x/y indicators.
- Icon mapping is reversed: port uses `gridOn.svg` when grid is visible and
  `gridOff.svg` when hidden, so the default toolbar shows the wrong icon.

### 8.3 [P1] Editor toolbar lacks pressed states and adds a non-original hover ring
Official CSS uses dedicated `:active` artwork for every toolbar control:
`goPressed.svg`, `stopPressed1.svg`, `scenePressed1.svg`,
`addTextPressed.svg`, `resetAllPressed.svg`, plus state art (`fullOn2/fullOff2`,
`gridOn/gridOff`, `go.svg/stop1.svg`). No circular hover highlight.
Port:
- Uses no pressed artwork for fullscreen, grid, background, text, reset, or
  Go/Stop; it only swaps pressed art on the top-left logo, the sprite-card paint
  brush, and the camera overlay buttons (`editor.rs` toolbar, line ~706–850).
- Draws an invented translucent 46%-diameter white hover circle behind every
  toolbar icon when hovered.
- Active/resting mapping for fullscreen, Go/Stop matches official CSS; only the
  Grid icon mapping is inverted (see 8.2).

### 8.4 [P2] Stage border/shadow and content offset by 1 px
Official `.stage.normal` is 480×360 **content** plus 1 px `#B3B3D2`
(`#D0D1D2` for normal border color per CSS) border, outer 482×362 at (287, 74),
plus shadow `1px 1px 3px #D0D1D2`. Stage content origin is (288, 75).
Port draws the 480×360 content at (287, 74) with border inside and no shadow.
(Note: the earlier suspicion that official stage x should be 333 px from the
`.stage.editable` CSS rule was wrong — the live Stage constructor uses
`setStageScaleAndPosition(scaleMultiplier, 46, 74)`, giving x = 241 + 46 = 287.
The port's stage origin is correct; only the 1 px border/shadow handling
differs.)

### 8.5 [P2] Papercut edge is synthetic
Official `#blockspalette .papercut`: white 3 px lip + 7 px `papercut.png`
texture (repeated) + box-shadow `0 2px 6px #333`. Port draws rectangular
translucent shadow bands with no papercut texture (`blocks_ui.rs`).

---

## 9. Left Sprite Panel

### 9.1 [P1] Clicking a selected sprite's name does not open Paint
Official `Thumbs.js` opens the paint editor from either the paintbrush button or
the name label on the selected card. Port checks only `paint_r` (brush rect) in
`handle_base_input`; clicking the selected card's name just re-selects it.

### 9.2 [P1] Missing drag-and-drop copy gestures
Official supports two cross-panel drag gestures:
- Dragging a **sprite card** onto a different page thumbnail copies the sprite
  (including scripts/costume) to that page (`Thumbs.prepareToDrag` / `drop` →
  `Stage.copySprite`), highlighting the target page.
- Dragging a **block stack** from the scripts workspace over another character
  thumbnail of the same sprite type copies the script stack to that character
  (`ScriptsPane.blockFeedback`/`drop`, `Thumbs.quickHighlight`).

Port implements neither: block drags only resolve against the scripts
workspace, and sprite-card drags do not exist (click only).

### 9.3 [P1] Long-press and delete behavior differs
Official:
- Long-press can start shaking directly on a **stage** sprite (`Stage.startShaking`)
  as well as on side-panel cards.
- Shake mode shows the red X; clicking it deletes immediately.
- No right-click context menus.

Port:
- Long-press is only registered on side-panel cards and page cards
  (`editor.rs` ~2045).
- Adds non-original right-click menus: right-click block = delete stack;
  right-click sprite card/stage sprite = “Delete character?” confirmation modal.
- Adds non-original double-click on a stage sprite to open the paint editor
  (official double-click does not open paint; only the card brush/name does).
- Deletion goes through history (Ctrl/Z capable) rather than immediate delete,
  though undo capability itself is not a visual problem.

### 9.4 [P1] Dragging a sprite does not pause/resume its running scripts
Official `Stage.startSpriteDrag` calls `removeRunScript`/`stopThreads` for the
dragged sprite while dragging, then on release restores `ontouch` monitors.
Port's `StagePress` drag path does not stop/restart sprite threads.

### 9.5 [P1] Stage pointer hit-testing uses rectangles instead of artwork alpha
Official `Stage.whoIsIt` draws sprites into the working canvas and checks pixel
alpha (`Sprite.verifyHit`/working canvas), so clicks on transparent corners or
the empty whitespace of text sprites do not select them.
Port `stage.rs::hit_sprite` uses oriented bounding boxes for characters and the
full text bounding box for text; transparent regions select/drag the sprite.
(Runtime `touching` collision in `src/engine.rs` does use alpha masks when a
mask provider is available, so that part is aligned; this issue is the pointer
selection path.)

### 9.6 [P2] Card geometry minor mismatches
Official card width 230 px for selected (`viewOn.png`), 178×78 px for off cards;
thumb canvas at +5,+5; sprite name label font/ellipsis uses CSS metrics.
Port uses 228 px selected width, 79 px height, thumb image at +8,+10, and
truncates names by 14 characters rather than CSS ellipsis (`editor.rs`
~560–590, `draw_left_panel`).

### 9.7 [P1] Stage drag threshold and edge behavior differ
Official `Stage.mouseMove` / `wrapChar` / `wrapText`:
- Drag starts after 5 px at normal scale and 15 px in fullscreen.
- Dragging a character beyond a stage edge wraps it around to the opposite edge
  (left↔right, top↔bottom); text wraps within its extended horizontal range
  (`[480 - cx, 480]` when wider than the stage) rather than stopping.
Port (`editor.rs` ~1874–1905):
- Drag starts at a fixed 4 px regardless of fullscreen.
- Position is clamped to the stage via `stage::clamp_drag_position`, so sprites
  stop at the border instead of wrapping.
- Also, the port opens a paint/resize action for text resize handles which the
  reference app does not have (see 12.2).

---

## 10. Pages Panel

### 10.1 [P1] Page drag-reorder not implemented
Official has page drag reorder via `pageTarget.png` drop indicators and
`Stage.renumberPageBlocks` rewriting `gotopage` arguments after reorder. Port
has only click-select, delete, and add; no drag/drop reordering and no
`renumberPageBlocks`.

### 10.2 [P0/P1] `gotopage` arguments are not updated on page add/delete
Official:
- `Stage.removePageBlocks` scans every sprite's scripts on page delete:
  removes `gotopage` blocks pointing to the deleted page and decrements args
  above the deleted index.
- `Stage.renumberPageBlocks` remaps args by page identity after reorder.

Port: `Project::add_page_after_current` and `Project::delete_page`
(`src/model.rs:446–483`) only renumber `page.num`; block arguments are
untouched. Adding a page after the current page shifts page indices, and
deleting a page leaves stale `gotopage` targets. This is a real behavioral bug,
not just visual.

### 10.3 [P1] Page thumbnails are schematic, not canvas snapshots
Official `Page.updateThumb` snapshots the actual page rendering (sprites,
rotation/flip, text, balloons, background) into the page thumbnail image.
Port renders a simplified approximation in `draw_pages_panel` (truncated text
preview etc.) rather than a true snapshot.

### 10.4 [P1] Deleting the last page is blocked
Official deleting a page when none remain creates a fresh blank page with the
Cat mascot (`Stage.deletePage` fallback). Port's `delete_page` returns false when
`pages.len() <= 1`, and shake-mode delete only runs if `n_pages > 1`; a user can
never end up with a reset blank page via delete.

### 10.5 [P2] Deleting current page switches differently
Official switches the view to `pages[0]` after deleting the current page;
port switches to the neighbor `index.min(len - 1)`. Minor behavioral difference.

---

## 11. Scripts Workspace & Palette

### 11.1 [P0/P1] Scripts workspace scroll/pan/arrow affordances missing
Official `ScriptsPane.js` supports:
- Two-dimensional scrolling (horizontal + vertical).
- Dragging empty background to pan (`dragBackground`), with dynamic expansion
  of the scripting canvas.
- Edge arrow buttons (`arrowleft/right/up/down`) that appear only when content
  extends past the view in each direction.

Port has only a single `script_scroll: f32` vertical offset changed by mouse
wheel; no horizontal scroll, no background drag panning, no arrow affordances.

### 11.2 [P1] No shape-specific insertion carets / drag feedback
Official `prepareCaret` / `insertCaret` creates block-shaped ghost/caret feedback
at drop positions before insertion, and respects snap C-block geometry.
Port uses a generic yellow rounded dock highlight (`nearest_dock`), with no
block-shaped caret or sprite-thumb copy highlight.

### 11.3 [P0/P1] Palette tap inserts a block instead of showing the help balloon
Official `Palette.paletteMouseDown` wires each palette block through
`Events.startDrag(..., atclick=Palette.showHelp, athold=Palette.startShaking)`:
- A **click/tap** (movement under the drag threshold) does **not** insert a
  block. It calls `Palette.showHelp`, which draws a blue `#4682B5` balloon
  (`#4682B5` fill, 2 px stroke disabled, rounded 4 px corners + 11 px tail)
  36 px tall, minimum width 36 px, centered above the block, with bold white
  `paletteBalloonFont` 14 px text; the balloon auto-closes after 2000 ms.
- Dragging a block starts only after a 7 px movement threshold on desktop
  (`Events.startDrag` `delta = 7`); dropping outside the scripts workspace
  discards the temporary block (`deleteBlocks`).
- Starting a palette drag stops running scripts (`ScratchJr.stopStrips()`).

Port (`editor.rs` ~1978–2010, 1784–1835):
- A click with no movement **inserts a new block** into the selected sprite at
  staggered positions (120 + n×26, 22 + n×42), with `snap.wav` — the opposite of
  official behavior.
- Palette drag threshold is 5 px instead of 7 px.
- Starting a palette drag does not stop running scripts.
- No palette help balloons/block descriptions are exposed anywhere in the UI.
This also subsumes the earlier note that palette-click insertion was suspect:
it is confirmed different and is one of the clearest interaction mismatches.

### 11.4 [P1] Recorded sound long-press deletion missing
Official `Palette.startShaking`:
- Long-pressing a `playusersnd` block (recorded sound) for 500 ms adds the
  `shakeme` class and a `deletesound` badge (`closeit.svg`). Clicking it calls
  `Palette.removeSound`, which removes the sound, rebuilds the sprite's scripts
  so deleted sound indices are sanitized, records an undo entry, and returns to
  the Sound category.
- Long-press on any other block type falls back to `showHelp` instead of
  shaking.
Port lists recorded sounds as `PaletteItem::Block`, has no long-press/shake
state, no delete badge, and no sound-removal path in the palette.

### 11.5 [P1] Record palette slot artwork is custom
Official uses `assets/ui/recordslot.svg` (a green `#48CC7E` 3D block with white
microphone, baked into `BlockSpecs.mic`) and `BlockSpecs.mic` image.
Port draws a white rounded rectangle with `Microphone.svg` and an added red dot
at its corner (`blocks_ui.rs` ~295–327). Noticeably different appearance.

### 11.6 [P1] Undo/Edit button positions, disabled opacity, and pressed states
Official:
- `controlundo` is right-aligned 1 px, width 100 px → buttons at x ≈ 923 and
  973, top = palette y + 0.91vh = 477, each 50×50.
- Disabled buttons use `.disable { opacity: 0.5; background: undoOff.svg }`.
- Pressed states use `undopressed.svg` / `redopressed.svg`.
Port draws at x = 916 and 966 (7 px left), no `opacity:0.5` on disabled assets,
and never swaps pressed artwork.

### 11.7 [P2] Palette record help/flyouts and default hover not audited as matches
Palette item spacing and category tabs generally match official dimensions
(51×57 tabs at y=470, 354×66 tray image, 64 px palette height, 3 px papercut
overlap). Remaining palette issue is only the artwork/states above.

### 11.8 [P1] Non-original clipboard shortcuts and context actions
Port adds Cmd+C/X/V/D block clipboard shortcuts and right-click block delete,
which do not exist in the official Desktop reference. They are extra behavior,
not parity features. (If desktop convenience is wanted, keep them documented
as intentional deviations; otherwise remove to match the original input model.)

---

## 12. Text Sprites & Inline Text Panel

### 12.1 [P1] Text sprites do not wrap in the official app
Official `Sprite.recalculateText` measures single-line text width with
`canvas.measureText` using `bold ${fontsize}px Helvetica`, sets `w = round(w)+1`,
sets div width to `2*w`, and never wraps text. Long text extends/clips inside
the stage.
Port `stage.rs::text_sprite_size` approximates character widths (`0.56`/`0.58`
factors), wraps at max width 430, centers wrapped lines, and has an invented
"Text" placeholder/selection rendering. This changes both size and position of
long text, and inline editor vs committed layout.

### 12.2 [P1] Non-original orange selection frame and resize handles
Official text sprites have no persistent selection frame/handles; clicking a
text sprite opens the inline text editor directly (`Sprite.clickOnText`).
Sizing is done only through the AAA font-size menu.
Port draws an orange bounding rectangle with 4 corner handles and a bottom-right
resize handle, and keeps the selection after commit (user-requested earlier, so
this is a deliberate extra; it should be noted as such rather than “fixed” to
official behavior without confirmation).

### 12.3 [P1] Inline panel vertical placement is clamped
Official `setTextBox` places panel top at `box.y + globaly(stage) - 10` with no
vertical clamp; panel is anchored to the sprite. Port clamps `panel_y` to
`[44, 768 - panel_h - 6]` (`editor.rs` ~2922), so for sprites near the top or
bottom the panel detaches/jumps relative to the sprite.

### 12.4 [P1] Text panel x/size minor offset + font check
Official panel x = `-10 + 240 - round(470/2) + globalx(stage)` = −5 + 288 =
283 px (port uses STAGE_X − 5 = 282 px; 1 px off). Shell height/actions match
official CSS (width 486, input 480, actions 66, buttons left 10/400). The
inline input uses bold Helvetica at the sprite font size in official; port
passes `bold=true` here, which is correct, but the committed sprite is non-bold
Verdana (see 2.2).

### 12.5 [P1] Escape cancel and select-all behavior are non-original
Official: Enter blurs/commits, outside click blurs/commits, empty existing text
deletes on blur; there is no Escape-cancel semantics. Port Escape cancels
existing edit/closes menu; opening an existing text selects all text
(`focus_ready` select_all). Also port converts newlines to spaces while typing,
while official input can accept what the DOM field accepts (single-line input —
low impact). Decide whether to match official blur semantics exactly.

### 12.6 [P1] Text color/size palette values verified correct
Official sizes `[16,24,36,48,56,72]`, display glyphs `[12,16,24,36,48,56]`, 10
colors, max length 50; port matches these constants. Only geometry/font/weight
issues above.

---

## 13. Speech Balloons

### 13.1 [P0] Balloon visuals and anchoring are wrong
Official `Sprite.openBalloon` + `assets/balloon.svg` + CSS `p.balloon`:
- Blue `#28A5DA` rounded bubble with 1 px white outline (`balloon.svg` is an
  `<img>` whose width/height is image-sliced; tail shape part of image).
- Text: white, bold Verdana 14 px, centered, max width 200 px, wrapped via
  DOM `<p>` width updates; balloon width min 36, max 200 (+ 10×zoom).
- Position: anchored **above** sprite top: `dy = screenTop - h`, clamped to
  `dy >= 2` (stays at top edge when overlapping); tail clamped with 20 px
  margins.
- Balloon z-index 2 above page sprites; closed on stop/clear.

Port (`stage.rs::draw_balloon`/bubble code):
- White rounded bubble with dark border and dark text.
- Character-count wrapping with max width ~230 px instead of official DOM
  measurement (max 200).
- Moves bubble below the sprite when top clipped instead of clamping at y ≥ 2.
- Different tail geometry/color/spacing.

This is a high-visibility mismatch whenever `say` blocks run.

---

## 14. Library Modal (Characters / Backgrounds)

### 14.1 [P1] Library background image is sliced instead of scaled 100%
Official `libframe` CSS uses `libbkg.png` with `background-size: 100%` over the
full 1024×768 modal. Port draws `libbkg.png` in two slices (1024×618 and
1024×150), producing a visible seam/distortion of the background pattern.

### 14.2 [P1] Missing blank “none” thumbnail as first card
Official asset lists start with `{id:'none'}` (stage color `#F5F2F7` blank
thumbnail) for both character and background libraries. Selecting it creates a
blank character/background asset (and enables paint for character).
Port's grid begins directly with bundled/custom items and has no blank tile.

### 14.3 [P1] Missing separator between custom and bundled assets
Official inserts `<hr class="bigdivide">` between custom user assets and the
bundled library section. Port renders a single continuous grid.

### 14.4 [P1] No long-press delete for user library assets
Official `Library.selectAsset` has a 500 ms hold timer that adds `shakeme` +
red X (`closeit.svg`) to custom character/background cards; tapping X calls
`removeFromAssetList` and deletes the user asset.
Port library has no hold/shake mode and no delete badge/action at all.

### 14.5 [P1] Paint button enabled for non-paintable assets
Official disables the paint button (`off` class + opacity 0 + noPaint tooltip)
when the selected asset is not an editable native SVG (e.g. PNG or unsupported
format); only SVG assets activate paint.
Port keeps the paint button active for every asset and opens paint/blank
regardless (`src/app/library.rs`).

### 14.6 [P1] Header bar does not show selected asset name
Official `#assetname` starts empty and updates with the localized name of the
currently selected asset; title/localization uses library keys.
Port always displays fixed `"Choose a Character"` / `"Choose a Background"`
and shows raw asset file/name strings on cards (`library.rs` lines ~130–140,
200–260).

### 14.7 [P2] Library grid spacing will need retuning after restoring missing items
Current port totals/spacing must be adjusted once the first `none` card and the
`<hr class="bigdivide">` separator are restored; bundled item ordering and card
cell sizing should then be compared against `librarymodal.css`.

---

## 15. Paint Editor

### 15.1 [P0] Vector model is incompatible with official SVG editing
Official paint operates directly on SVG DOM objects (`Paint`, `PaintAction`,
`Path`, `SVGImage`, `Layer`):
- Library/background SVGs load as editable vector shapes.
- Select shows path control dots (`Path.editMode`), drags control points, joins
  path endpoints with snapping, continues paths, respects `stencil`/`staticbkg`/
  fixed layers, compound-path bucket fills, bring-to-front via 600 ms hold,
  object-group rotation, object-level clone/delete, etc.
- Saved costumes/backgrounds retain native SVG structure readable by the
  official app.

Port (`src/app/paint.rs`):
- Parses only its own custom SVG marker `id="sj-vector-layers"`; any other SVG
  (all bundled library assets, official sample SVGs) is rasterized into a flat
  base image (`new_character`/`new_library_character` lines ~802–940).
- Saves a custom SVG with embedded raster base + custom layer group; official
  cannot open these as editable vector objects.
- No node/control-point editing, no path endpoint snap/join/continuation, no
  SVG object grouping, no fixed/stencil background semantics, no compound-path
  fill; select/rotate/scissors/stamper operate on approximate raster regions or
  custom layer bounding boxes.

### 15.2 [P1] Default tool is Bucket instead of Path
Official `Paint.layout()` calls `Paint.selectButton('path')` before opening.
`initBkg()` for a brand-new blank background and `initSprite()` for a blank
character / native Jr SVG do not reset the tool, so blank/new canvases start
with the Path tool selected.
Port `PaintSession` starts with `Tool::Bucket` (`paint.rs` constructors). Note
only non-native-official SVG loads call `selectButton('paintbucket')` in the
reference; standard bundled/blank assets use Path.

### 15.3 [P1] New blank background canvas is white instead of #F5F2F7
Official `initBkg` sets background to `ScratchJr.stagecolor` = `#F5F2F7`
(`Paint.setUpCanvasArea` also sets main canvas `#F5F2F7`).
Port `new_background` blank base is pure `[255,255,255]` white.

### 15.4 [P1] Costume name field is off-center/too wide
Official `form.spriteform`: width 31.25vh = 240 px, centered in 1024 → x = 392,
height ~50, input width 240, font 20 px Verdana, color `#929497`.
Port `name_rect()` = `(360, 8, 248, 47)` → 32 px left of center and 8 px wider.
Background paint correctly hides name field.

### 15.5 [P1] Paint palette item artwork and states need parity
Verified geometric matches: workspace rect (112, 69, 800, 572), shape tools at
x=20 y=87 step 62.68, pen sizes `[1,2,4,8,16]` at y=340 step 45, right tool
groups at x=926 tops 139.4/288.4/436.6, swatches x=12+50col y=648+54row.
Remaining differences:
- Port draws color swatches as circles with its own grey rim/shadow code;
  official composes `swatchframe.svg` + a circular colored `swatchcolor` div +
  `splash.svg` / `splashshade.svg` for the active splash. Exact radii/rims and
  splash shape are not asset-identical.
- Official paint tool buttons use dedicated on/pressed assets per tool group;
  port approximates the active state with custom drawn outlines for several
  tools instead of swapping official button art.
- Camera is conditionally present in the official right palette
  (`iOS.camera == '1' && Camera.available`); port always shows it (see 16.1).

### 15.6 [P1] Non-original paint shortcuts
Port adds desktop-only `Alt`-click eyedropper sampling and `Cmd+Shift+X` crop to
selection (`paint.rs` ~2340, ~3099). Official reference has no eyedropper or
crop tool/shortcut; these are extra behaviors, not parity features.

### 15.7 [P2] Camera overlay geometry/backdrop mostly correct
Official camera mode uses `.modal-backdrop.dark` = `#333333` opacity 1, close
x=5 y=5 79×79, flip x=940 y=5 79×79 (hidden with 1 camera), snap centered
bottom y=679 79×79. Port matches these dimensions/backdrop; see camera-specific
issues in section 16.

---

## 16. Camera

### 16.1 [P1] Camera tool remains visible even with no camera available
Official right palette includes the camera tool only when
`iOS.camera == '1' && Camera.available`; the flip button is also hidden when
the device reports only one camera.
Port always draws the camera button in `right_tool_palette`; on tap it shows a
notice if unavailable. For exact parity, hide/disable the tool when no camera
device is present (desktop adaptation can decide whether to show it disabled
instead).

### 16.2 [P2] Camera implementation otherwise aligned
Masked live viewfinder, `#333` full-screen backdrop, 79×79 close/flip/snap at
the official coordinates, flip availability check (`camera_count() > 1`), and
capture compositing into the masked region are present. No other confirmed
camera geometry mismatch.

---

## 17. Recording & Sound UI

### 17.1 [P0] Recording dialog is a custom design, not the official recording UI
Official `Record.js` + `editormodal.css`:
- `.modal-backdrop` black at 0.8 opacity (port uses a different custom dim).
- Modal 241 × 219 px at left 40% (x≈410), top 32% (y≈246), background
  `#f9f9f9`, border radius 6 px; fade/slide transition from top −100%.
- Header `.toolbar`: 239 × 66 px, blue vertical gradient
  `#67afe5 → #4682b5` with `#4682B5`/`#355D7C` border and white 1 px bottom
  shadow, rounded top corners 6 px.
- Header actions: microphone asset 45 × 65 px on left; save/check button
  `.recorddone` 44 × 44 px (65 px `ok.svg` at 75% zoom) on right; clicking it
  calls `saveSoundAndClose` and records/closes; no Cancel.
- Sound box: left 20 px, top 20 px, 239 × 151 px.
- Volume meter: 13 vertical `indicator`/`soundlevel` bars (`soundvolume`
  container ≈197 × 44 px) driven by live input level, not a waveform.
- Controls: `.soundcontrols` 200 × 45 px, top 20 px; three 45 × 45 px circular
  buttons (record/stop/play) with 10 px horizontal margins, assets
  `recordoff/on.svg`, `stopoff/on.svg`, `playoff/on.svg`.
- Maximum recording length 30 s (`Record.time > 30` auto-stop); recorded sound
  count limit 6 enforced in the palette; recording again replaces the pending
  take; entering the dialog stops running scripts.
- No title text, no waveform graph, no timer text, no Start/End trim modal, no
  Cancel button.
- Reachability caveat: in the official desktop source the palette record slot
  only attaches `Palette.recordSound` when `isTablet` is true, with no secondary
  handler in `newToggleClicky`; consequently the official Electron desktop build
  likely cannot open this dialog at all. The port's recording feature is
  therefore a desktop extension; its UI should either match the reference
  modal above or be explicitly documented as an extension.

Port (`editor.rs` ~3312–3480):
- 440 × 348 px cream rounded panel titled “Recording a Sound”, huge waveform
  area, timer text, separate “Stop recording” and “Cancel” buttons, and a second
  trim modal with waveform + Start/End handles + Save/Cancel.
- Max duration and sound-count checks exist in code, but the entire
  visual/interaction design is invented.

### 17.2 [P1] Sound deletion/long-press shake behavior missing
Official sound palette long-press on a recorded sound enters shake and removes
the sound on X, rewriting scripts. Port has no such behavior (see 11.4).

---

## 18. Engine, Persistence, and Data Integrity

### 18.1 [P1] Page block argument renumbering bug
Covered in 10.2: `gotopage` args are not rewritten on page add/delete/reorder.
This can cause scripts to jump to wrong pages or target a nonexistent page.

### 18.2 [P1] Dragging blocks/sprites does not stop currently running scripts
Official stops execution when the user begins a palette drag
(`ScratchJr.stopStrips()` in `Palette.prepareForDrag`), when a sprite drag starts
(`removeRunScript` in `Stage.startSpriteDrag`), and when the recording dialog opens
(`Record.appear`). Port does not stop running scripts on palette/block drags or
recording open, and its sprite drag does not pause/resume per-sprite threads
(9.4). During playback the user can therefore drag scripts/sprites while the
engine keeps mutating state.

### 18.3 [P1] Autosave interval differs
Official `ScratchJr.autoSaveInterval = 30000` (30 s), checked when content is
changed and not on hold. Port debounce saves after 0.9 s whenever `dirty`
(`editor.rs` ~666–672). This is not user-visible in the UI but changes disk
write frequency and timing relative to exit/crash. Decide whether to keep
faster autosave as a deliberate reliability improvement.

### 18.4 [P1] Text sprite collision/geometry is approximate
Official text uses canvas-measured Helvetica bold widths and drawn glyph alpha
for hit-testing; port uses char-count heuristics (0.56/0.58 factor), wraps at 430
(no wrapping in official), and rectangular hit boxes. This affects:
- Visual position/size of text sprites.
- Click/drag selection only over glyphs vs whole rectangle.
- Engine `touching` excludes text in both official and port
  (`sprite_touching_any`), so that part matches.

### 18.5 [P1] Engine checks that passed / match official formulas
The timing formulas in `src/engine.rs` were checked and match official:
- Wait block = `n × 3.125` ticks.
- Green flag reset + `onflag`/`ontouch` startup.
- Reset stops active threads then homes sprites.
- Click starts `onclick` + page `ontouch`.
- Page goto applies 2-tick delay, switches page, reloads threads.
- Move/hop/turn/scale/show/hide durations mirror original values.
- `touching` excludes text sprites and uses 1.5× effect-box prefilter plus pixel
  masks when available.
No further confirmed engine math bug was found in this audit; remaining
interaction gaps are UI/drag/page-index related.

### 18.6 [P2] Storage backend intentionally differs
Port uses SQLite (`src/storage.rs`) and PNG project thumbnails; official uses
JSON/`localStorage`/Electron file system and JSON thumbnails. This is an
intentional implementation difference; no parity action unless exact file
format interoperability is required.

---

## 19. Deliberate / Already-Requested Deviations (do not treat as bugs unless re-approved)

These differ from the official reference but were explicitly requested or are
known implementation choices; keep documented separately in FEATURE_INVENTORY:

1. Lobby **Import** button removed; editor **Export/Save**, **Cmd+S**, and
   **Project Information** modal removed. (Official does have `#projectinfo` /
   infobox, so this is a deliberate omission; guide still mentions Project
   Info — see 7.1.)
2. Desktop-only: no iOS/Android builds, no true multi-touch gestures.
3. Recording feature exists on desktop (official desktop source gates it behind
   `isTablet`); if kept, its UI should match the reference modal or be clearly
   marked as an extension.
4. Project thumbnails are generated PNGs + SQLite storage rather than official
   JSON/legacy database.
5. Text sprite selection frame/resize handles were an earlier requested
   enhancement; official has no handles (see 12.2).
6. Hidden desktop shortcuts (block clipboard, paint crop/eyedropper) are
   non-original extras (see 11.8, 15.6).

---

## 20. Verified-as-Matching (avoid unnecessary rework)

- Stage origin: x=287, y=74 is correct (official 241 stageframe + 46, 74
  transform). Only 1 px border/shadow remains.
- Inline text panel x ≈ 282 matches official 283; width 486/input 480/actions
  66/buttons x+10 & x+400 match official CSS.
- Text sizes `[16,24,36,48,56,72]`, glyphs `[12,16,24,36,48,56]`, 10 text
  colors, max length 50 match.
- Font sizes/configs: block arg numbers use original `Number-01.png` /
  `Text-01.png` label artwork and colors; palette tool dimensions and official
  block assets look aligned.
- Settings locale list (12 locales, no Korean) matches official.
- Sample file list/order (8 projects) matches `media.json`; sample title keys
  and sample text keys are localized on import.
- Paint workspace/tool/swatch coordinates mostly match official CSS.
- Camera overlay button coordinates/backdrop match official CSS.
- Engine wait/run/touching formulas match official source (see 18.5).

---

## Recommended Fix Order

1. Startup flow: splash artwork/timing, Start landing screen, Getting Started
   tutorial, lobby logo back-to-start.
2. Home simplification: remove selection action bar/ellipsis/modals, auto-name
   new project, fix ctime ordering, long-press X delete only.
3. Samples: Quick Intro header + tutorial play button + tile geometry/title
   placement + look-mode open without importing copies.
4. Guide pages and footer: real illustrated/interactive layouts, correct footer
   tabs, scrollbars, entity decoding.
5. Settings geometry/typography/checkmark.
6. Global fonts + text sprite font/wrapping/selection behavior + speech balloon.
7. Editor: presentation mode, grid overlay/toggle icon, toolbar pressed states,
   palette click-help/balloon/record block/sound delete/undo opacity, stop-run
   on drag, scripts pan/arrows/caret, page reorder + `gotopage` renumbering +
   last-page behavior, sprite card→page copy.
8. Library: background scaling, blank tile, separator, user-asset delete,
   paint gating, selected-name header.
9. Paint: native SVG-compatible vector format + node editing + default tool/
   blank color/name field; align remaining palette states.
10. Recording modal (if kept) and camera availability gating.
11. Clean up non-original extras and localization gaps, then re-run QA/tests.
---

## 21. Resolution Pass (2026-12-19)

All desktop parity items identified above were addressed in the port:

- Startup/lobby: official splash → usage → Start flow, Home/Samples/Guide/Settings
  layouts, bundled fonts/artwork, ctime ordering, sample look mode with localized
  samples, custom non-native dialogs, removal of non-original Import/Export,
  Save Project, and Project Info controls.
- Editor: presentation mode, stage grid/border/numbers/cursor, single-line text,
  official speech balloon, alpha hit testing, 2D script scrolling with arrow
  controls, official dock/caret artwork, drag-copy between scripts and sprite
  cards, sprite-card → page copy, live page thumbnails, page append/reorder/
  delete semantics and `gotopage`/`nextpage` fixes, autosave, toolbar pressed
  assets, palette record slot/help/papercut/recorded-sound delete, and removal of
  non-original block clipboard shortcuts.
- Library/paint/recording/camera: library chooser rewrite with None tile, custom
  assets, separators and long-press delete; official vector paint layers loaded
  from bundled SVGs with editable recoloring via the bucket; default blank paint
  color `#F5F2F7`; official recording modal geometry; live masked camera fill.
- Desktop-only scope: mobile builds and multi-touch-specific code were removed.
  Non-original paint crop/eyedropper/delete shortcuts were removed.
- Verification: `cargo test` passes (43 unit + 9 engine integration + 5 persistence
  + documentation tests), `cargo check` has zero warnings, and the ad-hoc signed
  release bundle (`dist/ScratchJr.app` / `dist/ScratchJr.app.zip`) passed a
  bundled-sample smoke test.

Known implementation-level limitation: bundled SVG fills are edited as flattened
vector contours (including curves flattened into polylines), and freehand paint
strokes remain raster, so arbitrary SVG Bezier-node editing is not supported.

## 22. Active-runtime GPU / frame pacing pass (2026-12-19)

- Root cause of high active GPU use: egui renders on every device event (pointer moves, clicks, drags) and the runtime animation loop was previously scheduling up to ~47–60 fps full-window frames. The official ScratchJr engine instead advances and repaints on its 32 ms tick (~31 fps, quantized to 30 fps by a 60 Hz display), and static screens do no repainting.
- `ScratchJrApp::update` now enforces a 32 ms minimum frame interval, coalescing pointer/input events to the ScratchJr tick cadence; idle screens still schedule no frames at all.
- Repaint scheduling subtracts the current frame's render time and uses a calibrated timer offset so active scripts actually run at a stable 30 fps instead of drifting to ~47 fps.
- Page thumbnails continue to update only when runtime becomes inactive (matching official `Page.updateThumb()` on stop), never every animation frame.
- eframe uses the `wgpu` (Metal) backend instead of OpenGL `glow`.
- Lobby blue-rays animation runs at 20 fps (visually smooth for a 36° / 8 s rotation) and samples `rays.png` at its native 1223 px resolution rather than upscaling it 2× every frame.
- Verified: `cargo test` — 43 lib + 9 engine integration + 5 persistence passed; release build and app bundle rebuilt.

## 23. Paint editor character canvas and vector quality pass (2026-12-20)

- Character paint sessions now use the official `432 x 384` workspace minimum (or the source dimensions when larger) with the artwork centred at the original integer offset (`floor((432-w)/2)`, `floor((384-h)/2)`) instead of creating a canvas sized tightly to the sprite. This gives the same large grid workspace and sprite-to-canvas scale as the official app.
- Official library `.svg` characters are now parsed into vector fill **and** stroke layers over a transparent base (previously the whole SVG was double-drawn under fill-only layers, losing stroke-only paths such as Tic's mouth and thickening edges). Rounded outlines such as shoes are preserved.
- The on-screen canvas texture is rendered at up to 3x supersampling with tiny-skia anti-aliased fills and strokes over the raster base, so vector artwork and pen/line shapes stay crisp on Retina displays like the original live SVG DOM. Curve flattening resolution was increased for close-up smoothness.
- Saving a character crops the artwork bounds expanded by 20 SVG units, matching `SVGTools.calculateViewBox` / `saveShape`, so edited costumes retain correct sprite dimensions and stage scale.

## 24. Seven parity fixes (2026-12-20)

1. **ScratchJr branding:** window title and app name are now `ScratchJr`; the Start screen always draws `ScratchJrLogo.svg` (the usage-question screen is still the only screen that hides it), matching official `start.css`.
2. **Lobby Settings/Guide tabs:** hit rectangles now match the drawn gear (Settings) and book (Guide) positions; previously the tab mappings were swapped.
3. **Stage colour wash:** the official outside drop shadow/border is drawn before the clipped stage content instead of as a translucent rectangle over it, restoring vivid 480×360 backgrounds, sprites, and balloons.
4. **Delete with puff + drag z-order:** dragged block stacks and the dock caret are rendered in an unclipped top-level overlay above all editor panels; releasing outside the scripts workspace deletes the script with a short cloud-puff animation and `cut.wav`.
5. **Recorded sound labels:** script blocks now show their recording number instead of a hardcoded `?`.
6. **New blocks appear from above:** palette drags use the same top-level unclipped drag overlay, so blocks no longer emerge from behind the scripts clip.
7. **Official numeric keypad:** clicking a numeric `.numfield` opens the non-modal bottom-right `picokeyboard` (3×4 keys, keyup/keydown/delete assets, minus or blank space by block minimum, edit-first entry, ±99 validation, boing/keydown sounds, physical digit/backspace support, click-outside commit and single undo snapshot). Text arguments keep the custom modal.

## 25. Insert-between-blocks docking and repeat rendering parity (2026-12-26)

Inspected official `Scripts.js` / `Block.js` (`resolveDocks`, `available`,
`isValid`, `connectBlock`, `layoutStrip`, `layoutCshape`, `redrawShape`).

- **Insert between existing blocks:** every non-ending block now exposes its
  outgoing dock, not only the tail of a strip, so `nearest_dock` offers the
  joint between any adjacent siblings (top-level or inside a repeat body).
  `apply_drop` splices in place at `path.last() + 1`, then
  `normalize_sequence` reflows following siblings, repeat bodies, nested
  c-blocks, and enclosing top-level siblings with official dock geometry.
  Dropping at a repeat's inside dock prepends into its body, matching official
  `connectBlock(0, repeat, 1)`. Ending stacks are rejected between blocks and
  inside repeats per official `isValid`.
- **Dock geometry:** normal incoming docks stay at `y = 33`; repeat incoming
  docks sit at `height - 33`, so a repeat after a normal block now starts
  16 px above the previous block's top (previously flush at the same top, which
  misaligned its body). Repeat outgoing docks use `width - 12`; nested repeats
  use their own incoming-dock height, so each nesting level adds a 16 px top
  cap while keeping ordinary body blocks on the strip baseline.
- **Repeat artwork:** replaced the 3-slice draw with the official 9-slice
  `redrawShape`: fixed 92 px left / 83 px right caps, 29 px top cap, 53 px
  bottom legs, 1 px stretch columns for `hrubberband` and side strips for
  `vrubberband`. All slice dimensions are now multiplied by `scale`, fixing
  the mangled 0.65-scale palette repeat, and the vertical side strips fix tall
  repeats that contain nested repeats. The same 9-slice is used for shadows
  and highlights.
- **Repeat icon:** `Repeat.svg` (76×66) is now drawn at its native icon size
  pinned at `(w - 78, h - 82)` inside the C-block instead of being stretched to
  176×82.
- **Saved-project compatibility:** scripts loaded into the editor are reflowed
  once with the official dock rules, so projects saved by earlier builds get
  corrected repeat alignment automatically.
- **Verification:** added six unit tests covering non-tail dock candidates,
  top-level insertion between blocks with reflow, repeat-after-normal vertical
  alignment, insertion between repeat body blocks with C-block expansion and
  sibling shift, nested-repeat top-cap/baseline geometry, and end-stack
  rejection. `cargo test` passes: 50 lib + 9 engine integration + 5 persistence
  tests. QA screenshots verified palette repeat, script repeat, inserting a
  block between two existing blocks, inserting between repeat body blocks, and
  a nested repeat.

## 26. Block-drag feel, live caret preview, and intuitive repeat enveloping (2026-12-27)

Inspected official `ScriptsPane.js`, `Scripts.js`, `Block.js`, `Events.js`, and
`Scroll.js` for drag/animation and C-block semantics.

- **Pointer-following drag:** the dragged stack now stays under the pointer at
  all times and is never pulled onto a snap dock mid-drag. A separate grey caret
  ghost previews the snap destination (official `Events.dragcanvas` +
  `Scripts.insertCaret` split). Pointer-down frames are paced at 16 ms (60 fps)
  instead of the idle 32 ms cap, and desktop drag threshold is 7 px
  (`Events.delta`).
- **Official caret kinds:** caret selection now prefers `caretstart` for a
  dragged start block, `caretend` for a dragged stack ending in an End block,
  `caretrepeat` for a single empty Repeat, and `caretcmd` otherwise.
  `caretrepeat.png` is drawn with the 9-slice C-block stretch so it can wrap a
  chain.
- **Repeat enveloping (`snapCshape`):** dropping a single empty Repeat over an
  existing non-start block now wraps that block and its following chain,
  places the Repeat in the strip at the anchor's slot, reflows the chain 35 px
  into the C-block, and hoists a trailing End block outside the Repeat. A live
  flattened preview shows the chain already tucked into its final wrapped
  position before release, with the grey C caret marking the repeat slot.
- **Nested / adoption behavior:** dropping an empty Repeat onto an occupied
  Repeat body adopts the existing body into the new inner Repeat (nested
  repeats); `normalize_block_contents` recursively reflows nested repeats so C
  blocks grow upward around their body and ordinary body blocks keep their
  vertical baseline. Repeat growth no longer pushes body blocks downward.
- **Before-strip placement:** stacks can also be placed before a headless
  top-level strip via the tail's outgoing dock (`Before`), including a start
  block prepended to existing commands; start blocks remain forbidden after a
  block or inside a Repeat. `nearest_dock` chooses the closest valid dock
  (Wrap/After/Inside/Before) within the port's 54 px mouse-friendly radius.
- **Runtime parity:** picking up a workspace block stops running scripts like
  official `ScriptsPane.pickBlock`; palette drags already stopped strips.
- **Verification:** `cargo test` passes 58 lib + 9 engine integration + 5
  persistence tests (14 `blocks_ui` tests, including wrap start/tail, hoist
  End, occupied-body adoption, nested tail wrap, growth-up/baseline, Before
  repeat and start prepend). GUI QA verified live wrap preview over a chain,
  wrapped repeat drop, nested adoption drop, dragging a nested chain out/follow,
  and workspace drag attach; screenshots in `/private/tmp/anim_wrap_hover.png`,
  `/private/tmp/anim_wrap_drop.png`, `/private/tmp/anim_adopt_hover.png`,
  `/private/tmp/anim_adopt_drop.png`, `/private/tmp/anim_ws_drag.png`, and
  `/private/tmp/anim_ws_attach.png`.

## 27. Official caret reflow for insertion and Repeat wrapping (2026-12-27)

Rechecked official `Scripts.js` (`insertCaret`, `removeCaret`,
`snapToPlace`, `snapBlock`, `snapCshape`, `connectLast`, `layoutCshape`) and
`Block.js` (`resolveDocks`, `redrawShape`) to fix the remaining drag-preview
and Repeat-wrapping differences.

- **Caret as a real layout block:** the live drag preview now mirrors official
  `Scripts.insertCaret` by cloning the scripts, inserting a temporary grey
  caret block (`CaretStart`, `CaretEnd`, `CaretCmd`, or `CaretRepeat`) into the
  tree, and running the same `normalize_sequence` / `normalize_block_contents`
  reflow used for drops.  The preview tree is rendered once in script order
  and never saved or hit-tested; the unclipped overlay now draws only the
  dragged stack under the pointer.
- **Insertion between blocks:** hovering a normal block between two existing
  blocks inserts the grey caret at the outgoing dock, so the following blocks
  visibly displace to their final slots (65 px for a normal command caret)
  instead of waiting until mouse-up.  CaretStart prepending before a headless
  strip keeps that strip stationary at the caret's outgoing dock.
- **Repeat wrapping after a block:** dropping or hovering a single empty
  Repeat on a block's outgoing dock now follows official `connectLast`:
  the repeat adopts the following non-ending chain into its body, places the
  chain 35 px inside the C-block, and hoists a trailing End block back outside.
  Previously that candidate inserted an empty repeat before the chain without
  wrapping; only the separate anchor-incoming candidate wrapped it.
- **Repeat wrap snap geometry:** the `WrapChain` trigger target now uses the
  empty `caretrepeat` dock geometry (`anchor.x - 35`, `anchor.y + in_dock_y -
  49`) instead of the final wrapped height, so nested chains do not move the
  trigger upward during hover.
- **Nested adoption preview:** hovering an empty Repeat over an occupied
  Repeat body now previews the inner `CaretRepeat` wrapping the existing body,
  with the outer Repeat growing upward/rightward around the nested C-block
  before release.  `CaretRepeat` is treated as a C-block by sizing, dock,
  normalization and recursive drawing helpers; the caret silhouette uses
  `caretrepeat.png` 9-slice and the native `caretstart/end/cmd` assets with no
  shadow, icon, highlight or argument.
- **Drop parity:** `apply_drop` on an `After` dock adopts the following chain
  for a single empty Repeat with the same trailing-End hoist, so preview and
  dropped result are structurally identical.  Non-empty Repeat stacks still
  insert as a unit.
- **Verification:** added four `blocks_ui` tests for normal caret reflow,
  empty-repeat adoption after a previous block in preview and drop, nested
  adoption preview growth, and CaretStart prepending without displacement.
  `cargo test` passes 62 lib + 9 engine integration + 5 persistence tests
  (18 `blocks_ui` tests).  Release GUI QA verified insertion preview
  displacement (`/private/tmp/prev_insert_hover.png`), wrapped Repeat hover
  and drop (`/private/tmp/prev_wrap_hover.png`, `/private/tmp/prev_wrap_drop.png`),
  and nested adoption hover and drop (`/private/tmp/rel_prev_adopt_hover.png`,
  `/private/tmp/rel_prev_adopt_drop.png`).  Rebuilt, ad-hoc signed and
  zip-verified `dist/ScratchJr.app` / `dist/ScratchJr.app.zip`.

## 28. Paint editor: native vector model, camera clip images, curve and interaction parity (2026-12-27)

Rechecked official `Paint.js`, `PaintAction.js`, `Path.js`, `SVGTools.js`,
`Ghost.js`, `Layer.js`, `Camera.js`, `SVGImage.js` and `SVG2Canvas.js` and
replaced the remaining raster-era paint behaviour with the official SVG DOM
model.

- **Editable vector artwork:** imported `svglibrary` artwork is kept as the
  original nested `<g>` groups with named fill/stroke paths (`Body`,
  `BodyBorder`, ...).  Select/Rotate/Stamper/Scissors act on the top-level
  group; bucket targets the topmost/leaf rendered path and changes only its
  fill (plus stroke when fill == stroke), leaving no raster remnants.  Saved
  SVGs preserve path ids so the block-palette watermark still renders after
  editing.  Imported artwork is rasterised live with tiny-skia at supersampled
  resolution rather than being flattened.
- **Clone:** the stamper recursively clones the whole selected group,
  translates it by +5,+5, suffixes cloned ids (`_cN`), plays `copy.wav`, and
  returns to Select; a camera-filled shape keeps its photo clipped by the
  cloned shape.  The official 175-element layer cap (`SVGTools.getCount`)
  prevents over-large clones.
- **Camera fills:** the camera tool now follows `SVGImage.createImageFromFeed`:
  the target leaf path's rounded bounding box expanded by 20 (cropped to the
  workspace) is the photo viewbox; the live masked viewfinder shows the feed
  through that leaf silhouette; capture stores a PNG data-URI `<image>` clipped
  by the path as a vector layer (original path becomes a `fill="none"` border)
  instead of flattening artwork.  Moving/rotating carries the photo with the
  shape, the change is undoable, bucket on the image removes it and fills the
  shape with the current colour, and SVGs round-trip as `<defs><clipPath>` +
  `<g clip-path><image>` without confusing the photo for the workspace
  underlay.
- **Pen / curves / anchors:** freehand strokes are simplified (RDP) and stored
  as smooth cubic Bézier anchors sampled for rendering/hit-testing, joining to
  matching-colour/width open endpoints (prepend/append) with re-smoothing.
  Sparse anchors export as Catmull-Rom cubic `C` paths; edit dots use official
  colours (orange open endpoints, blue `#009eff` curve anchors, white polygon
  anchors), click inserts anchors, click deletes anchors (minimum 3 closed /
  2 open) and sparse-curve deletion resamples the curve between the remaining
  anchors.  Pen-tool clicks follow `setStrokeSizeAndColor` (`<id>Border`
  sibling redirect, border fill recolour, stroke colour/width styling).
- **Selection feedback / bounce-back:** hover outlines use official
  `Ghost.getKid` styling: solid 0.7-opacity black plus 0.7-opacity white
  dashed 5,5 outline at 3 px screen width.  Dropped selections whose union
  bounds no longer intersect the workspace are nudged back inside by
  75%/25% of their size with `boing.wav`, matching `PaintAction.stopDrag`.
- **Crop/export:** `export_crop` follows official `SVGTools.outsideBounds`:
  artwork starting outside the workspace or exceeding its dimensions saves the
  full 480 x 360 canvas; otherwise the artwork bounding box is expanded by 20.
- **Verification:** paint unit tests now cover vector Tic bucket recolouring,
  whole-group clone + translate, camera photo clipped to a vector shape with
  bucket removal and SVG round-trip, cubic freehand stroke export, anchor
  resampling, clone limit and drag bounce-back.  GUI QA on a fresh data
  directory verified crisp vector Tic, smooth cubic freehand stroke and saved
  SVG (`C` commands), live camera masked viewfinder, captured photo clipped to
  Tic's body silhouette, bucket restoring/filling the shape in red, selection
  edit dots, and preserved editor watermark.
- **Known remaining implementation approximations:** freehand stroke control
  points use Catmull-Rom interpolation rather than the official
  `Path.smoothPoints` variable-factor algorithm (visually equivalent smooth
  curves, slightly different control handles); compound-path creation /
  `relatedto` hole relationships for bucket-filling enclosed outlines are not
  modelled; imported cubic contours are flattened to sampled dense polygons
  unless they came from our sparse-anchor exporter.
