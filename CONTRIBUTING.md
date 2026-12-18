# Contributing to Lumina Player

Thank you for your interest in contributing to Lumina Player. This guide covers development setup,
checks and pull request expectations.

## Development setup

Lumina Player requires Rust 1.100 or newer (edition 2024) and the Linux system libraries needed by
GPUI, libmpv and the desktop integrations.

### System dependencies

Arch Linux:

```bash
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig \
  freetype2 expat clang pkgconf
```

Debian/Ubuntu 24.04+:

```bash
sudo apt-get install -y build-essential pkg-config clang libclang-dev \
  libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev \
  libegl1-mesa-dev libgl1-mesa-dev ffmpeg
```

Fedora:

```bash
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel \
  libxcb-devel fontconfig-devel freetype-devel expat-devel vulkan-loader-devel \
  mesa-libEGL-devel mesa-libGL-devel clang pkgconf-pkg-config ffmpeg
```

### Build and run

```bash
cargo build --locked
cargo run --release --locked -- [MEDIA...]
```

## Formatting, linting and tests

Run the same checks as CI before opening a pull request:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

Some headless playback tests require `ffmpeg` on `PATH` (they skip when it is unavailable). See
[docs/TESTING.md](docs/TESTING.md) for the test suite overview and the manual Wayland verification
checklist.

## Pull requests

- Keep each change focused and describe the motivation and user-visible behavior in the pull
  request description.
- Add or update tests for behavior changes and bug fixes where appropriate.
- Update affected documentation in `README.md` and `docs/` when behavior, configuration,
  keybindings or packaging changes.
- Preserve backward compatibility for existing `config.toml` files and SQLite databases unless a
  migration is included and tested.
- Ensure `cargo fmt`, `cargo clippy` and `cargo test` pass locally.
- Do not include unrelated refactors, formatting churn, generated artifacts or secrets.
- Use clear, lowercase commit subjects (for example `fix: ...`, `feat: ...`, `docs: ...`).

## Reporting issues

Use the GitHub issue templates for bug reports and feature requests. For security vulnerabilities,
follow [SECURITY.md](SECURITY.md) and do not open a public issue.

## License

By contributing, you agree that your contributions are licensed under the Apache License 2.0 and
that you have the right to submit them.
