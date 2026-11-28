# Cueframe

A desktop lighting-show designer and controller written in Rust with [egui](https://github.com/emilk/egui).
Design a rig in a 3D stage preview, patch real fixtures from a bundled offline library, program looks and cues,
and send them to lights over Art-Net or sACN.

![Cueframe live view with a 3D stage preview](docs/screenshot.png)

## Features
- 3D stage preview with moving heads, PARs, washes, beams, pixel bars, LED walls, haze, gobos and prisms
- Fixture patch with a bundled offline fixture library of about 2,400 fixtures (search, filters, channel modes)
- Live programmer: intensity, colour, a pan/tilt position pad with mouse-wheel fine tuning, beam and effects
- Scenes, a cue list with timecode and a music track, pixel mapping, MIDI input
- DMX output over Art-Net and sACN
- Effect machines: lasers, fog, hazer, confetti, CO2, sparks and flames

## Build and run
You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
cargo build --release
./target/release/cueframe
```

Options:
- `--screenshot <file.png>` saves a picture of the window after about 120 frames and exits.
- `--library <query>` opens the fixture library with a search.

Run the tests with `cargo test`.

On macOS, `./package-macos.sh` builds an installer package into `dist/`.

## Status
Cueframe is early, single-maintainer software (version 0.1). It is developed and tested mainly on macOS
(Apple silicon). Linux builds use the x11 and wayland backends but get less testing. Test your DMX output
on your own rig before relying on it for a show.

## Contributing
Bug reports, fixture-library fixes and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).
For security problems, see [SECURITY.md](SECURITY.md).

## Licence
Cueframe's code is released under the [MIT License](LICENSE).

The fixture library in `library/` is built from Open Fixture Library (MIT) and QLC+ (Apache 2.0) fixture
definitions; see [library/LICENSES.md](library/LICENSES.md) for attribution and full licence texts.
