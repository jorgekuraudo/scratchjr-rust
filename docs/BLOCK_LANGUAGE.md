# ScratchJr Block Language and Execution Semantics

This is the language reference implemented by `src/blocks.rs`, `src/model.rs`
and `src/engine.rs`, matching the original `BlockSpecs.js`, `Thread.js`,
`Runtime.js` and `Prims.js`.  The engine is UI-independent: drive it with
`Runtime::tick` every 32 ms (or `Runtime::update` with a real-time delta).

## 1. Execution model

* **Tick**: `TICK_SECONDS = 0.032` (32 ms), matching ScratchJr's
  `setInterval(..., 32)`.
* **Threads**: every running top-level script is a `Thread` with its own
  bytecode program counter, `wait_timer`, loop counters and primitive state.
  On each tick every runnable thread is stepped until it waits, yields or
  ends.  Threads therefore interleave cooperatively; independent scripts on
  one or many sprites run concurrently.
* **Yield points**: waiting prisms (`Wait`, movement steps, rotation steps,
  animation steps, sound playback, `EndStack`, `GotoPage`, message wait and
  `Forever`) pause only that thread.  `Repeat` yields once per iteration after
  jumping into its body; `Forever` jumps back to the first executable block
  (after a hat block, if present) and yields.
* **Repeat**: an iteration counter is initialised on the first `RepeatCheck`.
  `n < 1` or non-finite is treated as `1` (`repeat 0` runs once).  When the
  counter reaches zero the thread skips the body and yields one tick.
* **Cancellation**: `stop_all` stops every thread; stopping a thread finalises
  partially executed movement/rotation/scale primitives (`endPrim`), clears
  its sound handle and highlight.  `StopMine` stops every *other* running
  thread belonging to the same sprite and then yields.  A stopped thread can
  be restarted later from its hat block.
* **Green flag** (`run_green_flag`): stops everything, sends every sprite on
  the current page home (position, angle, scale, shown, flip, opacity), clears
  balloon state, then starts every `onflag` and `ontouch` script on the page.
* **Page load** (`load_page_threads`): resets sprites, then starts `onflag`
  and `ontouch` scripts.  `GotoPage` and the top-bar reset use `stop_all` +
  reset semantics.
* **Click** (`sprite_clicked`): starts the tapped sprite's `onclick` scripts
  and ensures all `ontouch` monitors on the page are running.
* **Touch monitors**: an `ontouch` script never ends; when its sprite overlaps
  another visible non-text sprite it runs the rest of the strip once, then
  returns to the monitor.  A monitor is never interrupted or duplicated by
  another trigger.

Block fields in memory:

```
Block { kind, arg, dx, dy, inside: Vec<Block> }
```

`dx`, `dy` are workspace layout offsets (virtual 1024×768 coordinates, scripts
area origin at y = 540).  `inside` is used by `repeat`.

## 2. Categories, palettes and artwork

Six categories in the original order (`CATEGORY_COLORS`):

| index | category | colour | palette contents |
| --- | --- | --- | --- |
| 0 | Trigger (yellow) | `#FFE75A` | `onflag`, `onclick`, `ontouch`, `onmessage`, `message` |
| 1 | Motion (blue) | `#4B8CC2` | `forward`, `back`, `up`, `down`, `right`, `left`, `hop`, `home` |
| 2 | Looks (pink) | `#CD7CD1` | `say`, spacer, `grow`, `shrink`, `same`, spacer, `hide`, `show` |
| 3 | Sound (green) | `#48CC7E` | dynamically generated from the selected sprite's sounds and recorded sounds (plus the record-slot action in the UI) |
| 4 | Control (orange) | `#FFBE57` | `wait`, `stopmine`, `setspeed`, `repeat` |
| 5 | End (red) | `#D62222` | `endstack`, `forever` |

Shapes (`Shape` / `Shape::asset`):

* `start` – start hats;
* `yellowCmd`, `blueCmd`, `looks` (pink), `sounds` (lime), `flow` (orange) –
  command blocks;
* `repeat` – C-shaped repeat block (`repeat.png`);
* `endshort` – end caps and `forever`;
* `endlong` – `gotopage`.

Every block has highlighted (`eh/*H.png`) and shadow (`shadow*.svg`/`.png`)
artwork in `assets/assets/blocks/`; icons live in
`assets/assets/blockicons/`.  Message blocks swap their icon between
`LetterGet_*` / `LetterSend_*` for the six message colours (`Orange`, `Red`,
`Yellow`, `Green`, `Blue`, `Purple`).  Speed menu icons are `speed0/1/2.svg`.

## 3. Block catalogue

All blocks present in `BlockSpecs.setupBlocksSpecs()` (free edition), including
palette and hidden/legacy caret entries.  "Shape" is the visual family;
"Icon" is the overlay file stem under `assets/assets/blockicons/`.

### 3.1 Trigger blocks (yellow start shape)

| block | arg | default / bounds | icon | execution |
| --- | --- | --- | --- | --- |
| `onflag` | none (`"null"`) | — | `greenFlag` | Start hat for green flag. When executed (e.g. nested) it is a no-op. Started by green flag and page load. |
| `onclick` | none | — | `OnTouch` | Start hat for a tap on the owning sprite. Started by `sprite_clicked`/stage click. |
| `ontouch` | none | — | `Bump` | Start hat for a bump with another visible sprite. Runs as a persistent monitor; body runs when touching and returns to the monitor. |
| `onmessage` | colour menu | `"Orange"`; one of `Orange, Red, Yellow, Green, Blue, Purple` | `LetterGet_<colour>` | Start hat for a message colour. Started by a matching `message` block. |
| `message` | colour menu | `"Orange"`; six colours | `LetterSend_<colour>` | Yellow command shape. Starts/restarts every matching `onmessage` script on the current page, then suspends the sender every tick until all spawned receiver threads finish, followed by a 2-tick tail. |

### 3.2 Motion blocks (blue command shape)

Distance unit is **24 stage pixels**; 1 stage grid cell is 24 px.  Default
`speed` is 2 (stage px per tick = 2× `speed`? see notes below).  All movement
wraps toroidally on the 480×360 stage (`Sprite.wrap`).

| block | arg | default / bounds | icon | execution |
| --- | --- | --- | --- | --- |
| `forward` | number | `1`, −20..20 | `Foward` | Sets `flip=false`; moves `arg*24` px to the right in steps of `2*speed` px, one tick per step plus a final snap tick. |
| `back` | number | `1`, −20..20 | `Back` | Sets `flip=true`; moves left by `arg*24` px with the same timing. |
| `up` | number | `1`, −15..15 | `Up` | Moves up (`-y`) by `arg*24` px, steps of `2*speed` px per tick. |
| `down` | number | `1`, −15..15 | `Down` | Moves down (`+y`) by `arg*24` px. |
| `right` | number | `1`, −12..12 | `Right` | Snaps angle to the next 30° multiple if needed, then rotates clockwise by `arg*30°` at `4*speed°` per tick, snapping to the exact final angle. |
| `left` | number | `1`, −12..12 | `Left` | Counter-clockwise equivalent of `right`. |
| `hop` | number | `2`, −15..15 | `Hop` | Runs an 11-step vertical arc using `HOP_LIST = [-48,-30,-22,-14,-6,0,6,14,22,30,48]`; y changes by `-hop_value/5 * arg`, clamped to `0..336` (status bar); each step waits `1 + floor(2^(2-floor(speed/2))/2)` ticks. |
| `home` | none | — | `Home` | Restores `homex/homey`, `homescale`, `homeshown`, `homeflip`, angle 0, opacity per `shown`; waits 1 tick. |

Speed factor: `2^(2 - floor(speed/2))`; at default `speed=2` a wait is 2
ticks.  Horizontal/vertical movement advances `2*speed` px per tick while
distance remains, then applies the exact remainder in the final tick and
wraps.  A zero argument skips movement after a short wait.  Stopping a thread
mid-move commits the remaining distance before cancelling.

### 3.3 Looks blocks (pink command shape)

| block | arg | default / bounds | icon | execution |
| --- | --- | --- | --- | --- |
| `say` | text | `"hi"` (localised default) | `Say` | Opens a speech balloon on the sprite for `max(30, round(chars/8)*30)` ticks (roughly 7–8 characters/second), then closes it and continues. The block starts the balloon immediately; subsequent ticks count down with 1-tick waits. |
| `show` | none | — | `Appear` | Sets `shown=true` immediately and fades opacity toward 1 in `speed/15` steps every 2 ticks (`floor(15/speed)` steps, 0 for speed 4). Updates `homeshown=true` unless this is the first block after a start hat or the thread is being stopped. |
| `hide` | none | — | `Disappear` | Sets `shown=false` immediately and fades opacity toward 0 with the same timing, updating `homeshown=false` under the same conditions. The renderer keeps drawing while `opacity > 0`, so the fade is visible. |
| `grow` | number | `2`, −10..10 | `Grow` | Adds `10 * arg * defaultScale / 100` to scale over `floor(5*|arg|/speed)` steps; each step every tick changes scale by `defaultScale*2*speed` (clamped to legal scale bounds), then snaps to the rounded target. |
| `shrink` | number | `2`, −10..10 | `Shrink` | Subtracts the same amount from scale. |
| `same` | none | — | `Reset` | Resets scale to `defaultScale` with grow/shrink-like timed steps, restoring `home_scale` if applicable; waits 1 tick when already at default. |

### 3.4 Sound blocks (lime command shape)

The sound category palette is built dynamically: the selected sprite's
`sounds` list plus `playusersnd` slots for recorded sounds.  `playsnd` takes a
sound filename (`"pop.mp3"` default); `playusersnd` takes a 1-based recorded
sound index string (`"1"` default).  Resolution follows `Sprite::sound_for_arg`:
numeric arguments (or numeric strings) index the sprite's `sounds` vector; a
non-numeric string is a filename.  Out-of-range numeric indices wrap for
`Arg::Num` and fall back to the first sound for numeric strings, mirroring the
original lookup.

| block | arg | default | icon | execution |
| --- | --- | --- | --- | --- |
| `playsnd` | sound name | `"pop.mp3"` | `Speaker` | Starts library/project audio playback and waits until the handle reports done; checks every 4 ticks. Missing sound handles advance immediately. |
| `playusersnd` | recorded index | `"1"` | `Microphone` | Same timing, resolving the numeric index to a recorded sound in the sprite's `sounds` list. |

### 3.5 Control blocks (orange command / red end shapes)

| block | arg | default / bounds | shape/icon | execution |
| --- | --- | --- | --- | --- |
| `wait` | number | `10`, 0..50 | orange / `Wait` | Sets `wait_timer = round(n * 3.125)` ticks (the original tenth-of-a-second unit) and advances. Other scripts are unaffected. |
| `setspeed` | speed menu | `1` (`speed0`=0, `speed1`=1, `speed2`=2) | orange / `speed1` | Sets `sprite.speed = 2^arg` (1, 2 or 4), waits 1 tick. Affects subsequent movement, rotation, grow/shrink, hop and show/hide timing. |
| `stopmine` | none | — | orange / `Stop` | Stops every other running thread owned by the same sprite (finalising their partial primitives); this thread yields and continues next tick. Other sprites' scripts are untouched. |
| `repeat` | number | `4`, 0..24; C-shape | `repeat.png` / `Repeat` | Runs its body `max(1, n)` times; each iteration yields once; nested repeats work independently via per-instruction counters. |
| `endstack` | none | — | red short / none | Waits 10 ticks, then ends the script. |
| `forever` | none | — | red short / `Forever` | Loops back to the start of the script (after the start hat) every tick. Stops are handled by green flag/stop button/page switch. |
| `gotopage` | page number string | `"2"` | red long / none | Waits 2 ticks (0.1 s), then stops all scripts, switches to the 1-based target page, resets sprites and auto-starts the target page's `onflag`/`ontouch` scripts. Invalid page numbers leave the block active without advancing. |

### 3.6 Hidden / legacy blocks

| block | execution |
| --- | --- |
| `caretstart`, `caretend`, `caretcmd` | Caret display markers; decoded and ignored (no-op) by the engine. |
| `caretrepeat` | Decodes as `repeat`. |
| `stopall` | Referenced in the original `Prims.table`; in editable projects it is represented by the global stop button, not a palette block. No project-level block is emitted by the current Rust UI. |

## 4. Block interactions and concurrency rules

* **Multiple scripts**: all top-level scripts on the current page may run at
  the same time; independent `onflag` scripts on one sprite or multiple
  sprites interleave tick-by-tick. A blocking primitive in one script does not
  pause others.
* **Restarting**: triggering the same script's hat block restarts that
  thread from the top (including resetting its loop counters and timers),
  except `ontouch` monitors which persist. `onclick` starts when the stage
  sprite is tapped; `message` restarts matching receivers.
* **`stopmine`**: only cancels sibling threads of the same sprite; the current
  thread continues after yielding once. `ontouch` monitors on that sprite are
  also stopped by `stopmine` because they are threads of the same sprite.
* **`message`**: sender visits every sprite on the page, restarts all
  `onmessage` strips with the same colour, and blocks until those receiver
  threads finish (including their own waits/loops if they terminate). A
  receiver that never ends (e.g. `forever`) keeps the sender waiting until a
  stop/restart cancels it. After receivers finish, it waits two extra ticks
  before moving on.
* **Page switching**: `gotopage` stops *all* threads (including other sprites
  and senders), switches `currentPage`, resets each sprite on the new page to
  home, clears balloons, and starts the new page's `onflag` and `ontouch`
  scripts. The same path is used by `Runtime::goto_page` and `next_page`.
* **Visibility and home**: only a `Home` block, green flag or page load
  restores home state; `Show`/`Hide` update `home_shown` when executed as
  normal commands. `Grow`/`Shrink` update `home_scale`.
* **Speech balloons**: `say` sets `balloon` on the sprite; it is cleared when
  the block times out or the thread ends/cancels.
* **Sound**: each thread has at most one active audio handle; stopping or
  ending a thread stops its handle. Library sounds and recorded sounds share
  the same path so recorded WAVs play through the same runtime backend as
  `pop.mp3`.

## 5. Behavioural reference and tests

The original semantics are in
`src/app/src/editor/engine/{Runtime,Thread,Prims}.js` and the block metadata in
`src/app/src/editor/blocks/BlockSpecs.js`.  Automated coverage in this port:

* unit tests in `src/engine.rs` (compile targets, movement/turn timings,
  repeat/forever, waiting, concurrency, `stopmine`, scale/visibility, messages,
  page switch, sound pacing, touch/click triggers, speed/hop);
* `tests/engine_integration.rs` (sequential/repeat/rotation, forever +
  cancellation, wait isolation, `stopmine`, appearance/say, message routing,
  page transition, click + sound, green-flag reset);
* `tests/project_persistence.rs` (script JSON roundtrip, save/edit/reload,
  `.sjr` export/import).

Known approximation: `ontouch` collision uses a 1.5× effect box plus an
oriented-rectangle SAT test instead of raster alpha-mask intersection.  This is
documented in `docs/FEATURE_INVENTORY.md`.