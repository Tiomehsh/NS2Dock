<p align="center">
  <img src="docs/icon.png" width="120" alt="NS2Dock">
</p>

<h1 align="center">NS2Dock</h1>

<p align="center">
  <strong>A native Nintendo Switch 2 companion suite for Apple Silicon Macs</strong><br>
  <sub>SwiftUI desktop app · Single-binary Rust core engine · Zero runtime dependencies</sub>
</p>

<p align="center">
  <a href="README.md">简体中文</a> · <a href="README.en.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/Tiomehsh/NS2Dock/releases/latest"><img src="https://img.shields.io/github/v/release/Tiomehsh/NS2Dock?color=0A84FF" alt="Latest Release"></a>
  <img src="https://img.shields.io/badge/macOS-14.0%2B%20Apple%20Silicon-000000?logo=apple&logoColor=white" alt="macOS 14+ Apple Silicon">
  <img src="https://img.shields.io/badge/UI-SwiftUI-0A84FF?logo=swift&logoColor=white" alt="SwiftUI">
  <img src="https://img.shields.io/badge/Core-Rust%201.90%2B-DEA584?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Dependencies-Zero%20Runtime-34C759" alt="Zero Runtime Dependencies">
</p>

---

## Download

Grab the prebuilt bundle from the [latest release](https://github.com/Tiomehsh/NS2Dock/releases/latest) (no external runtime dependencies required):

| File | Description |
|---|---|
| [NS2Dock-v1.0.0-macos-arm64.zip](https://github.com/Tiomehsh/NS2Dock/releases/latest/download/NS2Dock-v1.0.0-macos-arm64.zip) | Prebuilt Apple Silicon app bundle — unzip and drag `NS2Dock.app` to `/Applications` |
| [SHA256SUMS.txt](https://github.com/Tiomehsh/NS2Dock/releases/latest/download/SHA256SUMS.txt) | SHA-256 checksums |

> The bundle is ad hoc signed (not notarized). On first launch, right-click **NS2Dock.app → Open** if Gatekeeper prompts, or run `xattr -dr com.apple.quarantine /Applications/NS2Dock.app`.

## Features

| Module | Capabilities |
|---|---|
| **Install & Transfer** | Inspect NSP / XCI / NUP metadata and verify NSZ / XCZ naming; generate clean ASCII filenames with Title ID and integer version tags; queue Base → Update → DLC transfers over USB (MTP / direct) or FTP. |
| **Unpack & Split** | Split multi-title packages by title with output verification; CLI also provides `split --fat32` for FAT32 volume slicing. |
| **Games & Mods** | Browse installed titles and deploy or manage mods over FTP. |
| **Homebrew Store** | Browse the homebrew catalog, sort by release date / name / size, preview install changes, protect user configs, capture pre-update rollback snapshots, and uninstall cleanly by manifest. |
| **File Manager** | Browse the SD card over FTP, edit text files inline, and recursively upload or download directories while filtering macOS metadata junk. |
| **Backups** | Create and restore configuration and data snapshots with per-file SHA-256 verification. |

## Architecture

```mermaid
flowchart LR
    UI["NS2Dock.app (SwiftUI)"] <-->|"JSON / Streaming NDJSON"| Core["ns2dock-core (Rust)"]
    Core -->|"IOKit / nusb (USB & MTP)"| NS2["Nintendo Switch 2"]
    Core -->|"suppaftp (FTP)"| NS2
    Core -->|"reqwest + rustls"| Store["Homebrew Catalog & Releases"]
```

- Self-contained `.app` bundle linked only against macOS system libraries (including IOKit for USB).
- Requires no Python, Rust toolchain, libusb, or Homebrew installation to run.

## Requirements & Keys

- **Platform**: macOS 14.0 or later on Apple Silicon.
- **Keys (optional)**: Needed only for local inspection or unpacking of encrypted packages. Select your `prod.keys` in **Settings** or place it at `~/.switch/prod.keys` (a standalone CLI binary also checks `prod.keys` next to itself). Keep keys out of the repository and app bundle.

## Build & Install

Requires **Xcode Command Line Tools** and **rustup** (toolchain pinned in [core-rs/rust-toolchain.toml](core-rs/rust-toolchain.toml), crates pinned in `Cargo.lock`).

```bash
# Build locally and open
./build.sh --no-install
open NS2Dock.app

# Build and install to /Applications/NS2Dock.app
./build.sh
```

> The app is ad hoc signed locally and atomically published after code-signature verification.

## CLI & Testing

Invoke the bundled Rust engine directly from the terminal:

```bash
NS2Dock.app/Contents/Resources/ns2dock-core --help
```

See [core-rs/README.md](core-rs/README.md) and [core-rs/PROTOCOL.md](core-rs/PROTOCOL.md) for engine architecture and JSON/NDJSON schemas.

Run the full verification suite (formatting, Clippy, Rust contract tests, Swift model decoding, and loopback FTP/HTTP fixtures without modifying `/Applications`):

```bash
cd core-rs
rustup component add rustfmt clippy
./tests/check.sh
```
