<p align="center">
  <img src="docs/icon.png" width="120" alt="NS2Dock">
</p>

<h1 align="center">NS2Dock</h1>

<p align="center">
  <strong>面向 Apple Silicon Mac 的 Nintendo Switch 2 原生管理套件</strong><br>
  <sub>SwiftUI 原生界面 · 单文件 Rust 核心引擎 · 零外部运行时依赖</sub>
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

## 下载与安装

前往 [最新 Release](https://github.com/Tiomehsh/NS2Dock/releases/latest) 直接下载预编译应用包（无需配置任何运行环境）：

| 文件 | 说明 |
|---|---|
| [NS2Dock-v1.0.0-macos-arm64.zip](https://github.com/Tiomehsh/NS2Dock/releases/latest/download/NS2Dock-v1.0.0-macos-arm64.zip) | Apple Silicon Mac 完整应用包，解压后拖入 `/Applications` |
| [SHA256SUMS.txt](https://github.com/Tiomehsh/NS2Dock/releases/latest/download/SHA256SUMS.txt) | 发布包 SHA-256 校验文件 |

> 应用采用本地 ad hoc 签名（未经过 Apple 公证）。首次打开如遇系统拦截，请在访达中右键点击 **NS2Dock.app → 打开**，或在终端执行 `xattr -dr com.apple.quarantine /Applications/NS2Dock.app`。

## 功能一览

| 模块 | 说明 |
|---|---|
| **安装游戏** | 解析 NSP / XCI / NUP 元数据并校验 NSZ / XCZ 命名；自动生成规范的 ASCII + Title ID / 版本号文件名；按「本体 → 补丁 → DLC」顺序通过 USB（MTP / 直连）或 FTP 批量推送。 |
| **拆包** | 将整合包按 Title 拆分并校验导出结果；CLI 支持 `split --fat32` 按 FAT32 单卷上限切片。 |
| **游戏与 Mod** | 浏览主机已安装游戏与元信息，通过 FTP 快速部署、查看与管理 Mod。 |
| **软件商店** | 浏览自制软件目录，支持按更新时间 / 名称 / 体积排序、安装差异预览、保护用户配置文件、更新前自动创建回滚快照以及按清单精准卸载。 |
| **文件管理** | 通过 FTP 直接浏览 Switch 2 SD 卡目录、在线编辑文本配置、递归上传与下载目录（自动过滤 `.DS_Store` / AppleDouble 杂项文件）。 |
| **备份** | 创建与恢复主机配置文件及数据快照，所有快照文件均经 SHA-256 逐一校验。 |

## 架构概览

```mermaid
flowchart LR
    UI["NS2Dock.app (SwiftUI)"] <-->|"JSON / 流式 NDJSON"| Core["ns2dock-core (Rust)"]
    Core -->|"IOKit / nusb (USB & MTP)"| NS2["Nintendo Switch 2"]
    Core -->|"suppaftp (FTP)"| NS2
    Core -->|"reqwest + rustls"| Store["Homebrew 目录与发布源"]
```

- 应用本体与核心引擎打包为单个 `.app`，仅链接 macOS 系统框架（含 USB 所需的 IOKit）。
- 运行时无需安装 Python、Rust、libusb 或 Homebrew。

## 运行要求与密钥

- **系统**：macOS 14.0 或更高版本（Apple Silicon）。
- **密钥（可选）**：仅在本地解析或拆包加密游戏包时需要。请在应用 **设置** 中选择自己的 `prod.keys`，或将其放置于 `~/.switch/prod.keys`（独立运行 CLI 时也会读取可执行文件同目录的 `prod.keys`）。请勿将密钥放入仓库或应用包内。

## 从源码构建

需要 **Xcode Command Line Tools** 与 **rustup**（工具链版本固定在 [core-rs/rust-toolchain.toml](core-rs/rust-toolchain.toml)，依赖版本锁定在 `Cargo.lock`）。

```bash
# 仅构建到当前目录并运行
./build.sh --no-install
open NS2Dock.app

# 构建并安装到 /Applications/NS2Dock.app
./build.sh
```

> 应用使用本地 ad hoc 签名；安装前脚本会校验签名与 Bundle ID，并在验证通过后原子替换。

## 命令行与测试

所有功能均可通过内置 CLI 直接调用：

```bash
NS2Dock.app/Contents/Resources/ns2dock-core --help
```

详细模块说明与协议规范请参阅 [引擎开发文档](core-rs/README.md) 和 [通信协议清单](core-rs/PROTOCOL.md)。

运行完整回归测试（包含格式化、Clippy、Rust 契约测试、Swift 解码验证及回环 FTP/HTTP 演练，不改动 `/Applications`）：

```bash
cd core-rs
rustup component add rustfmt clippy
./tests/check.sh
```
