# NS2Dock

Native macOS companion app (SwiftUI + Python core) for managing Nintendo Switch 2 homebrew, game packages, mods, SD card files, and configuration snapshots.

## Features

- **Install Games**: Inspect NSP/XCI/NSZ/XCZ headers, sanitize package names, split >4 GiB files for FAT32, and push via SeedSwap USB or FTP.
- **Unpack**: Extract and inspect package contents.
- **Games & Mods**: Manage installed titles and deploy LayeredFS / RomFS mods over FTP.
- **Homebrew Store**: Browse, search, install, update, and roll back Switch 2 homebrew with automatic pre-update snapshots.
- **File Manager**: Full FTP SD card browser with inline text editor, drag-and-drop upload, recursive download, and quick-jump shortcuts.
- **Backups**: SHA-256 verified configuration snapshots and store rollback recovery.

## Requirements

- macOS 13+ (Apple Silicon or Intel) with Xcode Command Line Tools (`swiftc`)
- Python 3.10+ with dependencies in `core/requirements.txt`
- `libusb` (`brew install libusb`) for SeedSwap USB transfers
- Place your console `prod.keys` at `~/.switch/prod.keys` (or configure its path in Settings)

## Build & Run

```bash
pip3 install -r core/requirements.txt
./build.sh
open NS2RomTool.app
```
