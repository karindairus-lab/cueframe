# Contributing to Lumora

Thanks for helping. Small, focused pull requests are easiest to review.

## Before you start
- For a bug, open an issue with your OS, Lumora version, what you did, what you expected and what happened.
  A saved show file (`.lumora`, or `.cueframe` from an earlier version) or a screenshot helps a lot.
- For a larger feature, open an issue first so we can agree on the approach.

## Development
```sh
cargo build
cargo test
cargo run -- --screenshot /tmp/lumora.png   # quick visual check
```

Please make sure `cargo build` has no warnings and `cargo test` passes before you open a pull request.
Add or update a test in `src/checks.rs` or `tests/` when you change behaviour.

## Fixture data
The bundled library comes from Open Fixture Library and QLC+. Fixes to a fixture definition are best sent
upstream to those projects too, so every user of the data benefits.

## Licence
By contributing, you agree that your contribution is released under the project's [MIT License](LICENSE).
