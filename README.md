# NS2Dock

A native SwiftUI companion app for Nintendo Switch 2 on Apple Silicon Macs. The app bundles a single Rust command-line engine, `ns2dock-core`, and communicates with it using JSON and streaming NDJSON.

## Features

- **Game packages** — Inspect NSP/XCI metadata, read NUP package information and check NSZ/XCZ filenames. Generate ASCII names with Title ID and integer version tags when available.
- **Unpack** — Split packages by title and check exported files. The CLI also supports raw FAT32 parts via `split --fat32`.
- **Transfers** — Queue base titles, updates and DLC for USB or FTP transfer.
- **Games & mods** — Browse installed titles and deploy mods over FTP.
- **Homebrew store** — Browse the catalog, preview changes, protect configuration files, keep pre-update rollback snapshots and uninstall packages.
- **File manager** — Browse the SD card, edit text files and upload or download directories over FTP.
- **Backups** — Create and restore configuration snapshots with SHA-256 verification.

## Requirements

The signed app runs on macOS 14 or later on Apple Silicon. It uses macOS system libraries, including IOKit for USB. No Python, Rust toolchain, libusb or Homebrew installation is required to run the app.

For local package inspection that requires keys, select your own key file in Settings or use `~/.switch/prod.keys`. A standalone CLI can also read `prod.keys` next to its executable. Keep key files out of the repository and the signed app bundle.

## Build and run

Install Xcode Command Line Tools and Rust via rustup. The project pins its Rust version in [rust-toolchain.toml](core-rs/rust-toolchain.toml) and its crates in `Cargo.lock`. From this directory, run

```sh
./build.sh --no-install
open NS2Dock.app
```

Running `./build.sh` with no arguments also installs the verified bundle in `/Applications/NS2Dock.app`. The app is signed locally with an ad hoc signature. Existing settings, caches and backups retain their original identifiers.

## Engine and development

```sh
NS2Dock.app/Contents/Resources/ns2dock-core --help
```

See the [engine guide](core-rs/README.md) and [protocol reference](core-rs/PROTOCOL.md). To run the [release checks](core-rs/tests/check.sh) without installing the app, use

```sh
cd core-rs
rustup component add rustfmt clippy
./tests/check.sh
```

The checks run the signed engine against generated packages and local FTP and HTTP fixtures. Swift decodes the responses using the app’s own models. USB transfers use a mock transport. Building and testing require no Python environment.
