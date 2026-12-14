# Lumora User Manual

[Tiếng Việt](USER_MANUAL.vi.md) · [Back to README](../README.md)

Lumora is a desktop 3D lighting visualizer and live show console written in Rust (`egui` + OpenGL 3.3 Core). Design stages, patch fixtures from an offline 2,400+ fixture library, program scenes and timecoded cue lists, and run live shows over **Art-Net**, **sACN (E1.31)**, **Enttec USB DMX Pro**, **MIDI**, and **Phone LAN Remote**.

---

## Table of Contents

1. [Quick Start & File Formats](#1-quick-start--file-formats)
2. [Interface Layout & Working Modes](#2-interface-layout--working-modes)
3. [Build Mode (`Stage` & `Patch`)](#3-build-mode-stage--patch)
4. [Program Mode (`Looks`, `Cues`, `Pixels`)](#4-program-mode-looks-cues-pixels)
5. [Show Mode (`Perform` — Live Operation)](#5-show-mode-perform--live-operation)
6. [Live-Show Safety Systems (`Blind`, `Prog Fade`, `Pyro Safe`)](#6-live-show-safety-systems-blind-prog-fade-pyro-safe)
7. [Setup Mode (`Output`, `MIDI`, `Remote`)](#7-setup-mode-output-midi-remote)
8. [Console Command Line (`/`) Reference](#8-console-command-line--reference)
9. [Keyboard Shortcuts & CLI Options](#9-keyboard-shortcuts--cli-options)
10. [Exports & Pre-Show Live Checklist](#10-exports--pre-show-live-checklist)

---

## 1. Quick Start & File Formats

### Building & Launching
```sh
cargo build --release
./target/release/lumora
```
To open the built-in 100K Mega-Festival rig (296 fixtures across 12 universes) directly in live performance mode:
```sh
./target/release/lumora ../concert_200.lumora --tab show
```
Or from the top-bar show menu (`Nightfall ▾`), choose **Open festival 100K (296 fixtures)** or **Open example**.

### Supported File Formats
- **`.lumora` / `.json`** — Unified native Lumora show format (saves stage geometry, `work_light` / `bloom` / `floor_gloss` / `lens_flare` levels, custom 2D layouts, profiles, patch, groups + submaster levels, selective presets, scenes, cues, pixel map, and MIDI mappings; JSON show files also open cleanly).
- **Fixture & Patch Imports (`Import`)** — Supports **GDTF**, **QLC+ (`.qxf`)**, **Open Fixture Library (OFL JSON)**, **MVR**, and **Patch CSV**.

---

## 2. Interface Layout & Working Modes

Lumora organizes every task into four modes on the **Vertical Mode Rail** (left edge):

| Mode | Shortcut | Screens | Purpose |
| :--- | :--- | :--- | :--- |
| **Build** | `⌘1` | `Stage`, `Patch` | Build 3D stage/venue/LED layouts, patch fixtures, organize groups |
| **Program** | `⌘2` | `Looks`, `Cues`, `Pixels` | Program programmer looks, presets, scenes, timecode cues, pixel maps |
| **Show** | `⌘3` | `Show` (`Perform`) | Clean live-performance deck (Pads, Busk, Group Masters, Beat FX, Pyro Safe) |
| **Setup** | `⌘,` | `Output`, `MIDI`, `Remote` | Configure Art-Net/sACN/USB DMX, DMX Monitor/Park, MIDI Wing, Phone Remote |

### Top Bar & Status Bar
- **Top Bar**: Show menu (`New`, `Open`, `Save`, `Export`, `Undo/Redo`, `Controls`), **Grand Master** slider (shown outside Show mode when the right Master column is hidden), **DMX LIVE / DMX OFF** status button (jumps to `Setup → Output`), and **Blackout** (`Space`).
- **Status Bar**:
  - **Command Line (`>`)**: Active on all screens except `Show` (press `/` to focus).
  - **Show Summary**: Active cue, fixture/universe count, stage dimensions, or status notifications.
  - **Telemetry**: `GPU` / `CPU` renderer badge, `FPS`, active DMX protocol rate (`40 Hz`), and `Timecode` (`HH:MM:SS:FF`).
- **Full View (`Expand`)**: Hides the rail and top bar for maximum 3D stage space while keeping a floating **Blackout** button in the top-right corner. Press `Escape` or `Exit full view` to return.

---

## 3. Build Mode (`Stage` & `Patch`)

### 3D Stage (`Build → Stage`)
- **Tools**: `Orbit` (camera), `Move` (`W`, `Option`-drag for vertical Y height), `Aim` (click any point on stage or floor to aim selected moving heads), `Rotate` (`E`, `Option`-drag for X tilt).
- **Grid Snap**: `Free`, `1 cm`, `5 cm`, `10 cm`, `25 cm`, `50 cm`, `100 cm`.
- **Camera Presets**: `Front` (`⌥1`), `3/4` (`⌥2`), `Top` (`⌥3`), `Side` (`⌥4`), `Back` (`⌥5`), and **`Focus`** (`Shift+F`, frames selected fixtures or scenery). Double-click in `Orbit` mode resets to `3/4`.
- **Stage View & 2D Layout Pro (`3D | Split | 2D`, `⌥L`)**: Switch between **3D Stage**, **Split (3D + 2D side by side)**, and **2D Layout View** (grandMA3-style) with `Top`, `Front`, and quantized matrix `Grid` projections (showing `(col, row)` cell coordinates in the hover HUD), bottom `Layouts` pool (`ALL`, `BEAM`, `SPOT`, `WASH`, `PAR`, `STROBE`, `PIXEL`, `FX`, plus user `Groups`), and a compact inline live Quick-Test strip (`Full`, `50%`, `Out`, `Locate`, plus 6 instant color swatches):
  - **Custom 2D Layouts**: Switch between `Auto (Stage)` and editable user layouts saved directly inside `.lumora` files (`+ Layout` clones current 2D positions into a new layout; `×` deletes the active custom layout).
  - **`Select` Mode & Ordered Selection (`1 → 2 → 3`)**: Dragging a marquee box left→right, right→left, or vertically builds an ordered selection (`Shift`/`Cmd` appends, `Alt` removes while preserving order). Use `Sel Visible`, `Odd`, `Even` (respects geometric selection order), `Invert`, **`Rev`** (reverse selection order), **`Sym`** (center-out symmetric order), **`Order`** (toggle glowing `1 → 2 → 3` flow path & badges), and `Fit`.
  - **`Arrange` Mode**: Toggle `Arrange` (or `⌘K → Toggle 2D Layout Arrange Mode`) to drag selected fixtures into custom 2D arrangements without changing their 3D stage coordinates (dragging from `Auto (Stage)` automatically creates `Layout 1`). Includes **`Align H`**, **`Align V`**, **`Dist H`**, **`Arc`**, and **`Reset 3D`** layout helpers.
- **View Menu**:
  - `GPU renderer`: Hardware-accelerated OpenGL 3.3 volumetric shader pipeline with **real-time planar mirror reflections** of trusses, fixtures, and LED walls on glossy catwalks & stage floors (Schlick Fresnel + 1 m touring deck seams), height-stratified 3D turbulent haze & atmospheric halo, dual-scale HDR bloom, and chromatic 6-point optical lens flare + anamorphic streaks.
  - **`Smooth motor physics`**: Simulates realistic moving-head pan/tilt mechanical inertia (`240°/s` pan, `190°/s` tilt with smooth deceleration near target) and a subtle ~90 ms halogen filament fade-down curve for conventional/blinder fixtures in preview, while keeping live DMX output instant and untouched.
  - `Ground grid` (`⌥G`), `Light beams` (`⌥B`), `Fixture labels` (`⌥N`), `Hide walls and roof` (`⌥H`), **`Work light`** (`⌥W`), **`HDR Bloom`**, **`Floor gloss`**, and **`Lens flare`**.
- **Quality**: `Saver`, `Low`, `Medium`, `High` (controls preview resolution scale and target FPS `24 / 30 / 40 / 60`).

### Scenery, Venues & Shaped LED Screens
- **Scenery Catalog (37 objects)**: Trusses, truss rings, towers, risers, speakers, line arrays, subwoofers, wedge monitors, barriers, catwalk/runway, round stages, audience crowds, tents, mirror balls, dance floors, and custom **Wavefront `.obj`** 3D mesh import.
- **LED Walls & Floors**:
  - 6 geometric shapes: `Rectangle`, `Diamond`, `Triangle`, `Circle`, `Hexagon`, `Chevron`.
  - 8 one-click **LED Stage Layouts** (`Diamond Center`, `Triangle Prism`, `Hex Honeycomb`, `Curved Arena`, `Arch + Wings`, `EDM Chevrons`, `Portal + Floor`, `Vertical Totems`) with optional `Replace existing LEDs`.
  - Content modes: `Solid`, `Image` (custom artwork PNG/JPEG), `Animated` (live audio-reactive equalizer visual), `Off`, plus cabinet grid overlay (`cols × rows`, module size, pitch).

### Patch (`Build → Patch`)
- **Patch Dialog (`+ Fixtures`)**:
  - Search the bundled **2,400+ fixture library** (`Search fixture library…`) by brand/model, kind, or channel count, pick a built-in template, or import GDTF/QXF/OFL.
  - Set fixture name, quantity, universe (`1..63999`), start address (`1..512`), `Find free range`, and `Mount on the floor`.
- **Fixture Table & Groups**: Edit name, universe, address, `Duplicate`, `Invert pan` / `Invert tilt`, and save **Fixture Groups** for quick selection and live Group Master faders.

---

## 4. Program Mode (`Looks`, `Cues`, `Pixels`)

### Programmer (`Quick`, `Pos`, `Beam`, `FX`)
Select fixtures from the stage or group chips, then adjust attributes in the right **Programmer** panel:
- **Quick Actions**: `Full`, `50%`, `0%`, `Locate` (100% white at Pan/Tilt `0°`), `Home`, and `Clear` / `Clear all`.
- **Position (`Pos` tab)**:
  - **12 Geometric Position Presets**: `Cross`, `Criss-Cross`, `Fan Out`, `Fan In`, `Center`, `Curtain`, `V-Shape`, `A-Frame`, `High/Low`, `Crowd`, `Sky`, `Split L/R`, computed from each fixture's real 3D mounting coordinate and rotation, with adjustable **Spread**.
  - **2D Pan/Tilt Pad**: Supports multi-fixture distribution modes **`Relative`**, **`Mirror` (Sym)**, **`Fan`**, and **`Absolute`**; independent axis locks (**`XY`**, **`Pan`**, **`Tilt`**, or hold `Shift` while dragging); **`Align P`**, **`Align T`**, and **`Flip`**. Editing Pan never corrupts Tilt (and vice versa), even when fixtures use a Position Preset. Scroll wheel over the pad nudges fine 16-bit steps (`Shift` = coarse, `Alt/Option` = ultra-fine).
- **Beam & Optics (`Beam` tab)**: `Zoom`, `Strobe`, `Color wheel`, `Gobo` wheel (built-in masks or custom user gobo images), `Gobo rotation` (stop / CW / CCW), `Prism` (`Beam count 2..16`, `Beam separation`, `Lock prism angle`, `Prism rotation`), `Frost`, `Focus`, `White / Amber / UV`, plus any fixture-specific extra DMX channels.
- **Effects & MAtricks (`FX` tab)**:
  - Built-in effects: `Circle`, `Figure eight`, `Pan sweep`, `Tilt sweep`, `Fan`, `Rainbow`, `Color wave`, `Chase`, `Pulse`, `Saw`, `Strobe`, `Pixel bands/ripple/checker/image`, plus independent `Tilt saw`.
  - **MAtricks**: `Wings`, `Blocks`, `Groups`, `Form` (`Sine`, `Triangle`, `Square`, `Saw Up`, `Saw Down`), and `Phase` (`0°..360°`).

### Selective Reference Presets & Scenes (`Program → Looks`)
- Click a scene to select it for editing. An amber outline marks the selection. A cyan `ON AIR` label marks playback. Double-click to trigger a scene or reopen its source FX when available.
- Choose `+ Page` → `Create page` to add a page. Leave the scene name blank for automatic numbering. `Record look` saves and plays the scene immediately. Enable `Blind` before recording to preserve live output.
- **Presets**: Store `All`, `Position`, `Color`, `Beam`, or `Dimmer` presets. Scenes referencing a preset update automatically whenever you click **`Upd`** on that preset, without overwriting other attributes.
- **Scenes**: Organize scenes across up to 20 pages, set `Fade` time, `Momentary flash`, `Scene level`, and **Merge Mode**:
  - `LTP` (Latest Takes Precedence — default)
  - `HTP` (Highest Takes Precedence for dimmer)
  - `Temp` (proportional blend by scene fader level)
- **Step Chase Builder**: Capture up to 128 steps, sync to BPM beats or seconds, set crossfade %, step lengths, and `Loop / Once / Bounce / Random`.

### Cue List & Timecode (`Program → Cues`)
- Multi-track cue list with `GO ›`, `‹ Back`, `Play cues`, `Auto follow`, interactive visual cue timeline, `Delay`, `Fade`, `Hold`, and **`MIB` (Move-In-Black)** to pre-position dark fixtures before the next cue reveals them.
- **Reference Audio**: Load audio/video to detect BPM and waveform, then auto-place cues on song sections or fixed bar intervals.

### Pixel Mapper (`Program → Pixels`)
- Configure `Bands`, `Ripple`, `Checker`, or `Image` (import PNG/JPEG) with custom colors, `Mirror`, `Grid cols × rows`, `Speed`, and `Scale`, then click **Apply to selected fixtures**.

---

## 5. Show Mode (`Perform` — Live Operation)

Show mode is a distraction-free performance surface (scene recording and editing are hidden to prevent accidental changes mid-show):
- **Right Master Column**:
  - `BPM` field + `Tap` tempo button.
  - **Speed Master** multiplier buttons: **`½×`**, **`1×`**, **`2×`**.
  - **Grand Master** vertical fader (`0–100%`).
  - **`Hold freeze`** (or hold `Tab` on Show), **`Hold strobe`** (or hold `Shift`), Strobe rate (`1–15 Hz`), mode (`All / Sweep / Bounce / Random`), `White` override, and **`Release all`**.
- **Bottom Dock (`Pads` | `Busk` | `Groups`)**:
  - **`Pads`**: Scene trigger pads with keyboard hotkeys (`1–9`, `0`, `Q–P`, `A–L`, `Z–M`), `ON AIR` / `FLASH` / `CHASE` badges, and individual scene level faders.
  - **`Busk`**: Live 3-column improvisation deck — pick target groups (`All` or any group) + smooth `Prog Fade` (`0s`, `0.5s`, `1s`, `2s`, `4s`), fire 1-click Position Presets & 10 vivid stage colors, and trigger live FX (`Static`, `Circle`, `Figure 8`, `Pan Sweep`, `Tilt Sweep`, `Fan`, `Rainbow`, `Chase`, `Pulse`, `Strobe`).
  - **`Groups`**: Vertical **Group Submaster** faders (`0–100%`) with quick `100` / `0` buttons and group selection on label click.
- **Beat-Synced FX Bar**:
  - When the Show dock is short, open `Beat FX ▾` beside the page selector to access these controls.
  - 4-beat LED indicator + `Sync 1` downbeat reset.
  - Quantize (`Now`, `Beat`, `Bar`), burst duration (`0.5b`, `1b`, `2b`, `4b`), `Loop` toggle, and triggers for **`Flame`**, **`CO2`**, **`Spark`**, **`Laser`**, **`Confetti`**, **`All Pyro`**, and **`Stop FX`**.

---

## 6. Live-Show Safety Systems (`Blind`, `Prog Fade`, `Pyro Safe`)

Lumora includes stage-grade safeguards designed for real DMX hardware:

### Blind Programmer (`⌘B`) & Programmer Crossfade (`Prog Fade`)
- Enable **`Blind`** in `Program` (or via `⌘B` / `blind on`) to preview programmer edits on the 3D stage while **live DMX output stays completely isolated** (`dmx_source` continues running active cues/scenes untouched).
- Click **`Apply`** (`⇧⌘B` / `blind apply`) to push the blind programmer live. If `Prog Fade` (`0.0–10.0s`) is set, DMX crossfades smoothly from the current live state rather than snapping. If `Hold freeze` is active, DMX stays frozen until freeze is released.

### Pyro & Laser Safety Lock (`Pyro Safe`)
- **Locked by Default**: `Pyro Safe` starts **engaged** on app launch, `New`, `Open`, and `Demo` shows.
- **What It Covers**: Protects **Flame**, **CO2**, **Spark**, **Confetti**, and **Laser** fixtures (including imported GDTF/QXF/OFL fixtures and hazard channels inside multi-function lights, while leaving pan/tilt free).
- **Final Output Gate**: Hazard channels are zeroed as the **very last step before DMX packets leave** (overriding scenes, programmer, and even parked/channel overrides). Beat-synced FX triggers are refused while locked, and engaging the lock clears any active FX loops. `Hold freeze` never holds pyro fixtures.
- **Unlock Hold**: When you unlock `Pyro Armed`, any pyro fixture with a non-zero level stays held at `0` until its commanded level returns to `0` once — preventing an accidental instant burst on unlock.
- **Stale-Frame Cut & Clean sACN Stop**: If the UI stalls (e.g., inside a modal file dialog) for > **200 ms**, network/USB DMX senders automatically zero pyro/laser hazard slots instead of repeating an active burst. Stopping sACN transmits three zero frames before `Stream_Terminated`.

---

## 7. Setup Mode (`Output`, `MIDI`, `Remote`)

### DMX Output & Monitor (`Setup → Output`)
- **Protocols (40 Hz)**:
  - **Art-Net** (UDP `6454`): Broadcast (`255.255.255.255`), Localhost, or unicast to nodes found via **`Scan nodes`** (ArtPoll / ArtPollReply).
  - **sACN / E1.31** (UDP `5568`): Multicast or Unicast with configurable `Priority` (`0–200`).
  - **Enttec USB DMX Pro**: Serial `57600 8N2` (`Scan USB` to list ports, select target universe).
- **DMX Monitor & Test/Park**: Switch between universes (`U1..`), view live 512 channels in 4 banks (`1–128` .. `385–512`), hover to inspect fixture/attribute, and click any channel to **Test / Park** a fixed DMX byte (`0–255`).

### MIDI & Timecode (`Setup → MIDI`)
- **Sync**: Follow **MIDI Clock** (BPM + Start/Stop transport) and **MIDI Timecode (MTC)**.
- **Live Wing Mapping (21 Targets)**: Use **`Learn control`** (with hardware connected) or **`Manual bind`** (Channel `1..16`, `CC` or `Note`, Key `0..127`) to map physical faders and pads to:
  - Continuous Faders: `Grand master`, `Selected intensity`, `Scene level`, `Group master` (bound to stable group ID), `Speed master`, `Programmer fade`.
  - Triggers & Playback: `Scene`, `Hold scene`, `Next cue`, `Previous cue`, `Blackout`, `Tap tempo`, `Sync downbeat`, `Blind toggle`, `FX: Flame`, `FX: CO2`, `FX: Spark`, `FX: Laser`, `FX: All Pyro`, `Stop FX`, `Release`.

### Phone LAN Remote (`Setup → Remote`)
- Starts an embedded HTTP server on **port 7000** with a pairing URL for iOS Safari / Android Chrome on the same Wi-Fi network — control scenes, cues, Master intensity, BPM tap, and Blackout from a phone or tablet.

---

## 8. Console Command Line (`/`) Reference

Press `/` on any Build, Program, or Setup screen to focus the command line:

| Command | Action |
| :--- | :--- |
| `fix 1..12 at 80` / `1 thru 8 @ full` | Select fixtures and set dimmer (supports `full`, `out`, `zero`, `%`) |
| `group <name\|#>` / `odd` / `even` | Select a saved group, or odd/even fixtures |
| `color <red\|green\|blue\|cyan\|magenta\|yellow\|amber\|pink\|white\|warm\|uv>` | Set color on selected fixtures |
| `pos <cross\|crisscross\|fanout\|fanin\|center\|curtain\|v\|a\|highlow\|crowd\|sky\|split>` | Apply geometric position preset |
| `preset <name\|#>` / `scene <name\|#>` / `cue <#>` | Apply preset, switch scene, or fire cue |
| `go` / `back` / `locate` / `home` | Cue playback or locate/home selected fixtures |
| `clear` / `clear all` | Clear selected or all programmer overrides |
| `blackout [on\|off]` | Toggle or set blackout |
| `blind [on\|off\|apply]` | Toggle Blind programmer or push live |
| `pt <seconds>` | Set Programmer crossfade time (`0–10s`) |
| `speed <multiplier>` | Set Speed Master (`0.25–4.0×`) |
| `pyro [lock\|unlock]` | Lock (`safe`) or unlock (`arm`) Pyro Safe |
| `park [U.]Ch at <0..255\|%>` / `unpark [U.]Ch\|all` | Park or unpark DMX channels |

---

## 9. Keyboard Shortcuts & CLI Options

### Keyboard Shortcuts
| Shortcut | Context | Action |
| :--- | :--- | :--- |
| `⌘K` | Global | Open **Quick Command Palette** (modes, camera, presets, `Reverse Selection Order`, `Center-Out Selection Order`, `Toggle 2D Layout Arrange Mode`, `Toggle Smooth Motor Physics`) |
| `?` / `⌘/` | Global | Toggle Controls & Keyboard Shortcuts guide |
| `Space` | Global (not typing) | Toggle Blackout |
| `Escape` | Global | Exit Full View, clear axis lock, or Release all playback |
| `/` | Non-Show screens | Focus Console Command Line |
| `1–9`, `0`, `Q–P`, `A–L`, `Z–M` | Global (not typing) | Toggle or Flash scenes on current page |
| `Hold Tab` / `Hold Shift` | `Show` | Freeze look smoothly / Momentary Strobe |
| `⌥1`..`⌥5` / `Shift+F` | Stage screens | Smooth camera: Front, 3/4, Top, Side, Back / Focus selection |
| `⌥L` | Stage screens | Cycle `3D` / `Split (3D + 2D)` / `2D Layout View` |
| `⌥W` / `⌥G` / `⌥B` / `⌥N` / `⌥H` | Stage screens | Toggle Work Light / Grid / Beams / Labels / Cutaway |
| `Q` / `W` / `E` / `R` / `B` | `Build → Stage` | Stage tools: Orbit / Move / Rotate / Aim / Box Select |
| `⌘A` / `⌥O` / `⌥E` | Non-Show screens | Select all / Odd / Even (respects ordered selection) |
| `⌘B` / `⇧⌘B` | Non-Show screens | Toggle Blind mode / Apply Blind to live DMX |
| `⌘1` / `⌘2` / `⌘3` / `⌘,` | Global | Switch to `Build` / `Program` / `Show` / `Setup` |
| `⌘S` / `⇧⌘S` / `⌘O` / `⌘N` | Global | Save / Save as / Open / New show |
| `⌘Z` / `⇧⌘Z` (`⌘Y`) | Global | Undo / Redo |

### CLI Options
```sh
lumora [SHOW_FILE] [--tab <name>] [--scene <name|index>] [--select <fixture>] [--size <WxH>] [--screenshot <out.png>] [--library <query>] [--icon <out.png>]
```

---

## 10. Exports & Pre-Show Live Checklist

### Exports (`Show Menu`)
- **Interactive Client Stage (`.html`)**: Self-contained offline 3D browser preview for clients (excludes private floor plans).
- **Patch CSV (`.csv`)** & **Equipment Report (`.txt`)**: Full universe/address sheet, cabinet pixel counts, and cue list summary.
- **Stage Image (`.png`)**: High-resolution `1600×900` stage render.

### Pre-Show Checklist
1. **Verify Patch & DMX**: Open `Setup → Output`, select `Art-Net` / `sACN` / `USB DMX Pro`, scan nodes/ports, and test individual channels in the **DMX Monitor**.
2. **Confirm `Pyro Safe` Status**: Keep `Pyro Safe` locked during line-check and programming; arm (`Pyro Armed`) only when the stage is physically clear.
3. **Use `Blind` + `Prog Fade` for Live Tweaks**: Press `⌘B` before adjusting positions/colors mid-show, verify in the 3D viewport, then press `⇧⌘B` (`Apply`) with a `0.5–2.0s` fade.
4. **Test Blackout & Release**: Verify `Space` (Blackout) and `Show → Master` (`Release all`) before doors open.

---

## 11. Pro Console, Automation & 3D Upgrades (Phases 1–5)

- **Fixture Editor & `.fxt`/`.pff` Importer**: Import FreeStyler / DMX Total-Pro `.fxt`/`.pff` files directly into `Build → Patch`. Use the 3-tab **Fixture Editor** (Channels with RGB/Pan-Tilt auto-fill, DMX & Safety with `±5` reset-collision protection, Wheels with **Live Wheel Fader**) or **Create on Faders** (Live Fader Builder) to map any fixture without a manual. See `AI_FIXTURE_GUIDE.md` for AI-assisted PDF-to-JSON profile creation.
- **Patch Grid 32×16 & Live Safety**: Toggle **Grid 32×16** in `Build → Patch` to drag-and-drop addresses or **Link `🔗`** identical fixtures onto the same DMX address (HTP merged). Cues support **Split Fade In/Out (`OUT FADE`)**; fixtures support **Wheel Auto-Blackout** (`0.33s`/`0.50s`) and **Front Display** center offset; Lamp ON/OFF & Reset require a **5-second continuous hold**; the Top-Bar **Smoke** button supports hold-to-fire and auto-timer (immediately cut by Blackout).
- **2-Way OSC, QR Remote & Extended I/O**: Configure 2-way **OSC** (`/lumora/go`, `/lumora/scene/<id>`, `/lumora/master`, OSC Learn, button/fader feedback) and scan the built-in **QR Code** in `Setup → Remote` to open the Phone/Tablet Remote with **2D Floorplan & 1.2s-hold Follow-spot Aim**. `Setup → Output` adds **Enttec Open DMX**, **uDMX**, **Probe USB**, **Art-Net Multi-NIC Broadcast**, **DMX Input + HTP Merge** (amber bars in DMX Monitor, gated by `Pyro Safe`), **Art-Net Timecode Flywheel**, and **Master Timecode Out** (Art-Net TC / MTC). `Setup → MIDI` adds **MIDI LED Feedback** for launchpads/wings.
- **Sound-to-Light (*Al Ritmo*) & AI Show**: Open `Show → AI / Audio` to capture **CoreAudio** mic/loopback audio with genre BPM clamping, Drop detection, and Silence resting. Enable **Al Ritmo** for beat-1 phrase rotation (25–50s), Drop Strobe, Tilt Min/Max + Aperture limits, and VU-Meter mode, or generate a 1-click **AI Show** (*Pulse*, *Mae*, *UCK*, *FX-Mix*). In `Program → Cues`, view the **16-band Spectrum** and run **✨ AI Auto-Program** across song sections (never touching Pyro/Laser fixtures).
- **Extended FX, Venue Rigs & Show Tools**: 26 built-in FX (`Spiral`, `Heart`, `Scissors`, `Star`, `Flower`, `Letter V/Z/Y/S`, `4-Colors+Strobe`), **Aperture**, **Live Pad Drag**, **Freeze FX → Chase** (double-click chase to reopen source FX), and 3 LED Pixel Bar modes. Save/load reusable **Venue Rigs (`.lumora-rig`)** to adapt shows to new rigs automatically, open fullscreen **`★ Favorites`**, pop out a **2nd-screen 3D Stage**, and restore from **Auto-Save / Rolling Backups** in the Show menu.
- **3D Optics, Auto-Rigging & Multi-Language UI**: New fixture optics include **Scanner**, **LED Ring (16 FX)**, **Strobe Strip (10 FX)**, **Pattern Laser (15 patterns × 52 colors)**, and **Ultra Shadow** occlusion (trusses/walls block beams while performers stay non-occluding). Use **Rig on Truss**, **Magnetic Snap** (`0.35m` for trusses/barriers), **Lock / Group Scenery**, and 17 new band/DJ/FOH/stairs/LED-letter props. Switch UI language anytime from **Show Menu → Language** (`English`, `Tiếng Việt`, `Español`, `中文`).
