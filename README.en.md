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

Grab the prebuilt app bundle from the [latest release](https://github.com/Tiomehsh/NS2Dock/releases/latest) (no terminal or external runtime required):

| File | Description |
|---|---|
| [NS2Dock-v1.1.0-macos-arm64.zip](https://github.com/Tiomehsh/NS2Dock/releases/latest/download/NS2Dock-v1.1.0-macos-arm64.zip) | Prebuilt Apple Silicon app — double-click to unzip and drag `NS2Dock.app` into **Applications** |
| [SHA256SUMS.txt](https://github.com/Tiomehsh/NS2Dock/releases/latest/download/SHA256SUMS.txt) | SHA-256 checksums |

### First-Launch Gatekeeper Prompt

Because the bundle is ad hoc signed (not notarized by Apple):

1. Open **Applications** in Finder, **right-click `NS2Dock.app` → Open**.
2. If macOS still blocks launch, open **System Settings → Privacy & Security**, scroll to the bottom, and click **Open Anyway**.

<details>
<summary>Alternative: clear quarantine via Terminal</summary>

```bash
xattr -dr com.apple.quarantine /Applications/NS2Dock.app
```

</details>

## Quick Start (GUI)

1. **Connect your console**: Open `NS2Dock`, enter your Switch 2's LAN IP in Settings (for FTP transfer, default port `5000`), or connect over USB.
2. **Transfer & manage**:
   - Drag game packages into **Install** to inspect, sort, and push over USB or FTP.
   - Use **Store** to install or update homebrew with automatic pre-update rollback snapshots.
   - Use **Album** with a USB-C cable plugged into the console's bottom port (**System Settings → Data Management → Manage Screenshots and Videos → Copy to a Computer via USB Connection**) to browse thumbnails, preview photos/videos, and batch-export to Mac.
   - Use **File Manager** to drag-and-drop SD card files or edit configs inline.
3. **Keys (optional)**: Only needed for local encrypted package inspection or unpacking — pick your `prod.keys` directly inside Settings.

## Features

| Module | Capabilities |
|---|---|
| **Install & Transfer** | Inspect NSP / XCI / NUP metadata and verify NSZ / XCZ naming; generate clean ASCII filenames with Title ID and integer version tags; queue Base → Update → DLC transfers over USB (MTP / direct) or FTP. |
| **Unpack & Split** | Split multi-title packages by title with output verification; CLI also provides `split --fat32` for FAT32 volume slicing. |
| **Games & Mods** | Browse installed titles and deploy or manage mods over FTP. |
| **Homebrew Store** | Browse the homebrew catalog, sort by release date / name / size, preview install changes, protect user configs, capture pre-update rollback snapshots, and uninstall cleanly by manifest. |
| **Album** | Connect directly to Switch 2's stock **Copy to a Computer via USB Connection** (`057e:2061`, with automatic macOS `ptpcamerad` reclaim); browse native thumbnails, filter by game or media type, view full-size screenshots and play `.mp4` clips with `AVKit`, and batch-export organized by game, date, or flat layout. |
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
