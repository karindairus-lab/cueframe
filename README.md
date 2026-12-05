# Lumora

A desktop 3D lighting-show designer and live console written in Rust with [egui](https://github.com/emilk/egui) and OpenGL 3.3 Core.
Design a rig in a GPU-accelerated 3D stage preview, patch real fixtures from a bundled offline library, program looks and timecoded cues,
and run live shows over Art-Net, sACN (E1.31), or Enttec USB DMX Pro.

![Lumora live view with a 3D stage preview](docs/screenshot.png)

## User Manual
- **[User Manual (English)](docs/USER_MANUAL.md)**
- **[Hướng Dẫn Sử Dụng (Tiếng Việt)](docs/USER_MANUAL.vi.md)**

## Features
- **GPU 3D Stage & Optics**: Hardware OpenGL 3.3 volumetric haze, multi-pass HDR bloom, PBR-like fixture materials, Fresnel lenses, rotating gobos, prisms, frost, shaped LED walls/floors, and realistic lasers/flames/CO2/sparks
- **Patch & Offline Library**: 2,400+ bundled fixtures (search, filters, channel modes) plus GDTF, QLC+ (`.qxf`), OFL, MVR, and CSV import
- **Programmer & Presets**: Intensity, color, multi-fixture 2D pan/tilt pad (`Relative`, `Mirror`, `Fan`, `Absolute`) with 12 geometric position presets, selective reference presets, MAtricks (`Wings`, `Blocks`, `Groups`), and pixel mapper
- **Live Show & Safety**: Dedicated `Show` mode (`Pads`, `Busk`, `Groups` submasters), `Blind` programmer isolation (`⌘B`) with smooth `Prog Fade`, Speed Master (`½× / 1× / 2×`), beat-synced FX triggers, and **`Pyro Safe`** output lock with 200 ms stale-frame protection
- **Hardware & Remote I/O**: **Art-Net** (with ArtPoll discovery), **sACN (E1.31)**, **Enttec USB DMX Pro**, 21-target **MIDI Wing** + Clock/MTC, DMX Monitor/Park, and **Phone LAN Remote** (port 7000)

## Build and run
You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
cargo build --release
./target/release/lumora
```

Options:
- `[show.lumora|.cueframe]` opens a show file directly.
- `--tab <name>` opens a specific screen (`stage`, `patch`, `looks`, `cues`, `pixels`, `show`, `output`, `midi`, `remote`).
- `--scene <name|index>` activates a scene on launch.
- `--select <fixture>` selects a fixture by name.
- `--size <WxH>` sets the initial window size (default `1240x790`).
- `--screenshot <file.png>` saves a picture of the window after about 120 frames and exits.
- `--library <query>` opens the fixture library with a search.

Run the tests with `cargo test`.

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
