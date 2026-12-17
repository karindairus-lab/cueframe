# Lumora

A desktop 3D lighting-show designer and live console written in Rust with [egui](https://github.com/emilk/egui) and OpenGL 3.3 Core.
Design a rig in a GPU-accelerated 3D stage preview, patch real fixtures from a bundled offline library, program looks and timecoded cues,
and run live shows over Art-Net, sACN (E1.31), or Enttec USB DMX Pro.

![Lumora live view with a 3D stage preview](docs/screenshot.png)

## 3D Visual & Fixture Previews

| Touring 3D Fixtures (Beam · Profile · 19-Cell Wash) | Blinder & 360° Pixel LED Tube |
|---|---|
| ![Touring 3D Moving Head Fixtures](docs/preview/fixtures-touring.png) | ![Blinder and Pixel LED Tube](docs/preview/blinder-tube.png) |

| Lit CO2 Plumes, Sparkular & Flame FX | 200-Fixture Arena Previs (GGX PBR · AgX · Dual-Kawase Bloom) |
|---|---|
| ![Lit CO2, Sparkular and Flame FX](docs/preview/lit-fx.png) | ![Concert 200 3D Stage Preview](docs/preview/concert-200.png) |

| Auto Lightshow Studio · Music Map + 3D Quick Director | Floor-to-Air Sky Crown & Timecode Movements |
|---|---|
| ![Auto Lightshow Studio Music Map and 3D](docs/preview/auto-mix-music-map.png) | ![Floor-to-Air Sky Crown 3D Stage Preview](docs/preview/auto-mix-skycrown.png) |

## User Manual
- **[User Manual (English)](docs/USER_MANUAL.md)**
- **[Hướng Dẫn Sử Dụng (Tiếng Việt)](docs/USER_MANUAL.vi.md)**

## Features
- **Touring-Grade 3D Fixtures & GDTF `.3ds`**: Detailed procedural 3D hardware across 3 LODs (beveled bases, OLED displays, omega C-clamps, swept yoke arms, convex AR-coated lenses, Profile framing modules, 19-cell Wash honeycombs, parabolic Blinders, 360° LED Tubes, and industrial FX units) plus articulated GDTF `.3ds` mesh import (Base / Yoke Pan / Head Tilt)
- **GPU 3D Stage, Optics & Volumetric Lighting**: OpenGL 3.3 Core **Cook-Torrance GGX PBR**, analytical Contact AO, roughness-aware planar floor reflections, **3D Perlin-Worley ray-marched volumetric haze** with IGN jitter & Dual-Lobe Mie scattering, **4-level Dual-Kawase HDR Bloom** (Karis anti-flicker), **AgX Punchy / ACES** tone-mapping with Exposure & dithering, **64×64 PCF dynamic shadows**, IES LM-63 photometry LUTs, Lux Heatmap, Tungsten Amber-Drift, Laser caustic surface hits, stage-lit CO2/smoke & Sparkular trails, live **IMAG** & **Syphon (IOSurface)** video walls with dynamic LED bounce, and 50+ stage & performer props
- **Patch, Offline Library, MVR & Fixture Editor**: 2,400+ bundled fixtures plus pure-Rust GDTF 1.1/1.2, MVR 1.6 (+ LAN **MVR-xchange**), QLC+ (`.qxf`), FreeStyler (`.fxt`/`.pff`), OFL, grandMA2 `<MA>` XML, and CSV import/export; **PDF 1.4 Lighting Plot & Patch Table**; **OpenEXR (`HALF`) & Radiance `.hdr`** linear HDR export; in-app 3-tab **Fixture Editor**, startup reset-collision safety (`±5`), **32×16 Visual Patch Grid**, and same-model **Link `🔗`** (HTP merge)
- **Programmer, Extended FX & Venue Rigs**: 26 built-in FX (`Spiral`, `Heart`, `Scissors`, `Star`, `Flower`, `Letters V/Z/Y/S`, `4-Colors+Strobe`, `Aperture`), **Live Pad Drag**, **Freeze FX → Chase**, multi-cell Pixel Mapping, selective reference presets, MAtricks, and **Venue Rig (`.lumora-rig`) Show Adaptation**
- **Timecode Sync & Auto Lightshow Studio**: External timecode lock (**MTC**, **ArtTimeCode**, **SMPTE LTC** audio input at 24/25/30 fps with Coasting/Hold/Locked states), independent **Preview vs Live** scrubbing, multi-track cues, and non-destructive **A/B Version** comparison; **Auto-Show Studio & Auto-Director** with spatial **Rig Topology** mirroring, 6+ **Genre Motion** profiles, 12 editable timecode movements (Move-in-Black **Concert Flyout**, 3-level **Wide Fan**, **Floor-to-Air Sky Crown + Halo Ring**, **Can-Can A/B**, **Tilt/Depth Waves**, **Build-Up Riser**, **Slow Arc**, **Tilt Bump**), **Prism** accents, **Warm Blinder 2700K**, **Pixel Bars FX**, **Music Map + 3D Quick Director Bar** (`⏮ Drop` / `Drop ⏭`, per-lane Mute/Lock/Regen, palette swatches), and strict **`Pyro Safe`** exclusion
- **Live Show, Sound-to-Light & AI Automation**: Dedicated `Show` mode (`Pads`, `Busk`, `Groups`, `AI / Audio`), **CoreAudio Live Audio Input**, **Al Ritmo** sound-to-light, **1-Click AI Show Generator**, **AI Timeline Auto-Program & 16-Band Spectrum**, **`★ Favorites`** fullscreen deck, **Pop-out 3D** window, **Auto-Save / Rolling Backups**, `Blind` (`⌘B`), **Split Fade In/Out**, Wheel **Auto-Blackout**, **Hold 5s** Lamp/Reset, Top-Bar **Smoke** timer, and **`Pyro Safe`** lock
- **Hardware, RDM, OSC & Remote I/O**: **Art-Net** (multi-NIC broadcast + ArtPoll + ArtSync + RDM E1.20 + Timecode In/Out with Flywheel), **sACN (E1.31 + Sync)**, **Enttec USB DMX Pro / Open DMX (FTDI) / uDMX**, **DMX Input + HTP Merge**, 2-way **OSC**, 21-target **MIDI Wing** + **LED Feedback** + Clock/MTC Out, **Phone/Tablet LAN Remote** with **QR Code** + **2D Floorplan Follow-spot**, and **4-language UI** (`English`, `Tiếng Việt`, `Español`, `中文`)

## Build and run
You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
cargo build --release
./target/release/lumora
```

Options:
- `[show.lumora]` opens a show file directly.
- `--tab <name>` opens a specific screen (`stage`, `patch`, `looks`, `cues`, `pixels`, `show`, `output`, `midi`, `remote`).
- `--scene <name|index>` activates a scene on launch.
- `--select <fixture>` selects a fixture by name.
- `--size <WxH>` sets the initial window size (default `1240x790`).
- `--screenshot <file.png>` saves a picture of the window after about 120 frames and exits.
- `--render-hdr <show> <out.exr|out.hdr> <time_s> <w> <h>` exports a linear HDR frame before bloom and tone-mapping.
- `--export-acceptance-pack <out_dir>` generates a console acceptance test bundle (GDTF, MVR, MA2 XML, Patch Report, PDF Plot).
- `--library <query>` opens the fixture library with a search.

Run the tests with `cargo test -- --test-threads=1`.

On macOS, `./package-macos.sh` builds an installer package into `dist/`.

## Status
Lumora is early, single-maintainer software (version 0.1). It is developed and tested mainly on macOS
(Apple silicon). Linux builds use the x11 and wayland backends but get less testing. Test your DMX output
on your own rig before relying on it for a show.

## Contributing
Bug reports, fixture-library fixes and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).
For security problems, see [SECURITY.md](SECURITY.md).

## Licence
Lumora's code is released under the [MIT License](LICENSE).

The fixture library in `library/` is built from Open Fixture Library (MIT) and QLC+ (Apache 2.0) fixture
definitions; see [library/LICENSES.md](library/LICENSES.md) for attribution and full licence texts.
