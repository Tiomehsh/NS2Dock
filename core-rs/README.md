# ns2dock-core

SwiftUI 使用 `Process` 启动 `Contents/Resources/ns2dock-core`。所有 32 个命令由 Rust 执行。应用包只使用 macOS 系统动态库，不携带密钥。参数、事件和 Swift 字段见[协议清单](PROTOCOL.md)。

## 构建

在 Apple Silicon Mac 上安装 Xcode Command Line Tools 及 rustup。工具链由 `rust-toolchain.toml` 指定，首次构建需要下载依赖。在仓库根目录执行

```sh
./build.sh --no-install
NS2Dock.app/Contents/Resources/ns2dock-core --help
```

- 不带参数的 `./build.sh` 还会把已签名的应用安装到 `/Applications/NS2Dock.app`。`--no-install` 只更新工作区的应用包。`--rust-preview` 保留旧预览目录 `app/.build/preview/NS2Dock.app`，使用同一套 Rust 构建。
- 构建脚本先在临时目录内编译、复制资源、签名并验证，成功后再替换目标。遇到不同的 Bundle ID、符号链接或资源目录内的 `prod.keys` 会拒绝替换。使用 ad hoc 本地签名，未做公证。
- 仅需命令行程序时，在本目录执行 `cargo build --release --locked`。文件位于 `target/release/ns2dock-core`。若环境中设置了 `CARGO_TARGET_DIR`，以该目录为准。
- 显式指定的有效密钥路径优先，其次是 `~/.switch/prod.keys` 和可执行文件同目录的 `prod.keys`。建议将密钥保存在签名包外。主机地址默认为空，CLI 也可使用 `NS2_SWITCH_IP`。FTP 默认端口为 5000。

## 模块和行为

- **cli、main、config** 管理参数、路径和逐行刷新。业务错误以 JSON 错误事件返回，诊断信息走 stderr。Swift 并行读取两个管道，收到合法 `done` 并正常退出后才报告流式任务完成。
- **rom** 处理 PFS0、HFS0、CNMT、NACP、TitleDB 和文件命名。使用 RustCrypto 及 XTS、CTR、RSA-PSS 检查元数据。NSZ/XCZ 延续文件名检查，NUP 读取 TOC 标识与可见元数据。它们不提供完整内部验签。标题编号缺失时不编造编号。
- **rom/export** 默认按标题拆包。`split INPUT DIR --fat32` 将原始字节按每卷最多 `0xffff0000` 字节保存，后缀从 `.00` 开始。分卷需按序拼回，不能单独安装。拆分和规范化均只读输入，避免覆盖同名输出。规范化保留原始签名，复检失败时不发布。检查内容 ID 使用 SHA-256 的前 16 字节，不能代替完整发行来源验证。
- **ftp** 使用 suppaftp 被动模式和 `LIST`。上传过滤 AppleDouble 等杂项文件，写入 FAT32 前检查整个队列，禁止删除根目录。递归传输跳过符号链接。下载先写同目录临时文件，收到成功应答并核对已知长度后才替换目标。
- **backup** 在原备份目录内原子发布快照。恢复先校验路径、长度和每个文件的 SHA-256，再连接 FTP。校验后的内容保存到匿名临时文件，需预留相应空间。恢复过程中逐文件检查远端大小。FTP 写入不具备全局事务，网络中断可能留下部分写入。
- **store** 使用 reqwest 和 rustls 访问目录及发布资源。中文词条编译时嵌入并随应用复制。检查下载摘要、ZIP 路径、受保护配置和 Sphaira 菜单同步。覆盖前先完成回滚快照，每个包成功更新后保留最近三份。中断后可从备份页手动恢复，新增文件不在旧快照中。共享目录缺少安装记录时，卸载范围限于安装包列出的文件。
- **push** 使用 nusb 通过 IOKit 枚举及收发 USB 数据，支持 MTP 目录、两种直接传输目标和 FTP 目录。按本体、补丁、DLC 排序。MTP 对事务编号、分片、确认应答和目标空间进行检查。
- **album** 通过 nusb 直连 Switch 2 官方系统相册接口（`057e:2061`），支持在 macOS 被 `ptpcamerad` 占用时自动重连恢复；提供按游戏分类扫描、单会话流式原生缩略图拉取、原文件预览读取以及按游戏/日期/平铺批量导出。

Bundle ID 沿用 `com.tiome.ns2romtool`，缓存及快照沿用 `~/Library/Caches/NS2RomTool` 和 `~/Library/Application Support/NS2RomTool/backups`，不迁移或重置既有数据。

## 回归测试

在仓库根目录执行以下命令。构建和测试只需上述开发工具及 rustfmt、Clippy，无需 Python 或 libusb。

```sh
cd core-rs
rustup component add rustfmt clippy
./tests/check.sh
```

脚本会构建并验证工作区的正式包，不安装应用。测试使用临时 HOME、临时密钥和回环 FTP/HTTP 服务。USB 探测会枚举设备，传输使用模拟接口，不向物理设备发送文件。真机传输仍需在设备上验证。

- `cargo test --release --locked` 可单独运行 Rust 单元测试和 [CLI 契约测试](tests/contract.rs)，验证命令集合、文件名、合成样本的逐字节导出、损坏输入拒绝、备份与商店回滚。
- `./tests/check.sh` 还会检查 arm64 架构、签名和动态库，使用签名包内的引擎运行契约测试，将响应交给 [Swift 解码器](tests/Decode.swift)，并测试 [EngineRunner](tests/Runner.swift) 的错误、取消与管道处理。
