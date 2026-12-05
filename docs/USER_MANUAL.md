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
./target/release/lumora ../concert_200.cueframe --tab show
```
Or from the top-bar show menu (`Nightfall ▾`), choose **Open festival 100K (296 fixtures)** or **Open example**.

### Supported File Formats
- **`.lumora`** — Native Lumora show format (saves stage geometry, profiles, patch, groups + submaster levels, selective presets, scenes, cues, pixel map, and MIDI mappings).
- **`.cueframe` / `.json`** — Legacy Cueframe and JSON show files open cleanly; legacy `.cueframe` files can be saved in place, while imported v1/v2 JSON shows prompt for a new `.lumora` destination so the original file stays untouched.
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
- **Camera Presets**: `Front`, `3/4`, `Top`, `Side`, and **`Focus`** (`Shift+F`, frames selected fixtures or scenery). Double-click in `Orbit` mode resets to `3/4`.
- **View Menu**:
  - `GPU renderer`: Hardware-accelerated OpenGL 3.3 volumetric shader pipeline (HDR bloom, 3D turbulent haze, Fresnel lenses, 3D surface illumination).
  - `Ground grid`, `Light beams`, `Fixture labels`, `Hide walls and roof` (cutaway).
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
- **Presets Pool**: Store `All`, `Position`, `Color`, `Beam`, or `Dimmer` presets. Scenes referencing a preset update automatically whenever you click **`Upd`** on that preset, without overwriting other attributes.
- **Scene Bank**: Organize scenes across up to 20 pages, set `Fade` time, `Momentary flash`, `Scene level`, and **Merge Mode**:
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
| `Space` | Global (not typing) | Toggle Blackout |
| `Escape` | Global | Exit Full View, otherwise Release all playback |
| `/` | Non-Show screens | Focus Console Command Line |
| `1–9`, `0`, `Q–P`, `A–L`, `Z–M` | Global (not typing) | Toggle or Flash scenes on current page |
| `Hold Tab` | `Show` | Freeze look smoothly |
| `Hold Shift` | `Show` | Momentary Strobe |
| `Shift+F` | Stage screens | Focus camera on selected fixtures/object |
| `W` / `E` | `Build → Stage` | Move / Rotate tool |
| `⌘B` / `⇧⌘B` | Global | Toggle Blind mode / Apply Blind to live DMX |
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
