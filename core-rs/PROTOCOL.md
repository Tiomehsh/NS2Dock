# ns2dock-core 命令行协议

参数见 [cli.rs](src/cli.rs)，命令分发见 [main.rs](src/main.rs)。[AppState.swift](../app/Sources/AppState.swift) 通过 [EngineRunner.swift](../app/Sources/EngineRunner.swift) 调用以下 32 个命令。响应由 [Models.swift](../app/Sources/Models.swift) 解码。构建与回归方法见 [README](README.md)。

`ns2dock-core [--ip HOST] [--port PORT] [--keys FILE] COMMAND ...`。默认依次取 NS2_SWITCH_IP 或空串、5000、用户目录 .switch/prod.keys 或程序同目录 prod.keys。显式存在的 keys 文件优先。Swift 会明确传入空 IP。

业务命令的 stdout 仅写 UTF-8 JSON，逐行 LF 并刷新。runJSON 取最后一行。runStream 逐行解码，允许末尾无 LF，成功必须以 done 结束并正常退出。业务错误输出 `{"ok":false,"event":"error","error":"消息"}` 并退出 1。参数错误退出 2，帮助退出 0。取消由父进程发送 SIGTERM。百分比为 0–100，速度为 MiB/s，索引从 1 开始。

## 调用入口

`+` 表示至少一个值。表中给出 Swift 的解码类型和首次调用位置。

|命令与参数|模式|Swift 解码类型|AppState 行|
|---|---|---|---|
| `inspect paths+` | JSON | InspectResponse | 292 |
| `rename path` | JSON | RenameResponse | 339 |
| `split path out_dir [--restore-cart-dist]` | NDJSON | StreamEvent | 507 |
| `normalize path out_dir` | NDJSON | StreamEvent | 376 |
| `push [--storage nand/sd/mtp_nsp/ftp_nsp] [--force] paths+` | NDJSON | StreamEvent | 421 |
| `device-status` | JSON | DeviceStatusResponse | 269 |
| `usb-probe` | JSON | UsbProbeResponse | 166 |
| `home-list` | JSON | SwitchOverviewResponse | 557 |
| `clean-nsp filenames+` | JSON | StreamEvent | 581 |
| `upload-mod tid local_dir` | NDJSON | StreamEvent | 605 |
| `store-catalog [--refresh] [--scan-sd]` | JSON | StoreCatalogResponse | 675 |
| `store-preview pkg_name` | NDJSON | StreamEvent | 709 |
| `store-install pkg_name [--overwrite-configs]` | NDJSON | StreamEvent | 755 |
| `store-uninstall pkg_name [--nro-only]` | JSON | StoreUninstallResponse | 787 |
| `store-favorite pkg_name state=on/off` | JSON | StreamEvent | 813 |
| `store-clear-cache` | JSON | StoreCacheClearResponse | 826 |
| `fs-list [path]` | JSON | FsListResponse | 854 |
| `fs-mkdir path` | JSON | StreamEvent | 891 |
| `fs-rename old_path new_path` | JSON | StreamEvent | 919 |
| `fs-delete path [--dir]` | JSON | StreamEvent | 936 |
| `fs-read-text path` | JSON | FsReadTextResponse | 961 |
| `fs-write-text path local_file` | JSON | StreamEvent | 988 |
| `fs-upload remote_dir local_paths+` | NDJSON | StreamEvent | 1017 |
| `fs-download remote_path local_dest [--dir]` | NDJSON | StreamEvent | 1057 |
| `backup-list` | JSON | BackupListResponse | 1090 |
| `backup-config` | NDJSON | StreamEvent | 1116 |
| `backup-restore backup_id` | NDJSON | StreamEvent | 1147 |
| `backup-delete backup_id` | JSON | StreamEvent | 1174 |
| `album-list` | JSON | AlbumListResponse | 1210 |
| `album-thumbs --cache-dir dir ids+` | NDJSON | StreamEvent | 1245 |
| `album-fetch id local_dest` | NDJSON | StreamEvent | 1310 |
| `album-export --out-dir dir [--organize flat/game/date] ids+` | NDJSON | StreamEvent | 1365 |

push 默认 nand。fs-list 默认 /。fs-write-text 的 local_file 是临时文件路径。fs-download --dir 的目标为父目录。split 默认按内容拆包。Rust 额外提供 CLI 参数 `split path out_dir --fat32`，与 `--restore-cart-dist` 互斥，每卷最多 4294901760 字节，事件格式与拆包相同，类型为 Part。写入 FAT32 文件时单文件上限为 4294967295 字节。

## Swift 字段

问号表示可缺失。嵌套结构同名引用，字段采用 CodingKeys 线名。

- **UsbDeviceInfo**  `vid: String`, `pid: String`, `mode: String`
- **UsbProbeResponse**  `ok: Bool`, `usb_devices: [UsbDeviceInfo]`, `usb_mtp_ready: Bool`, `usb_album_ready: Bool?`
- **DeviceStatusResponse**  `ok: Bool`, `keys_found: Bool`, `keys_path: String`, `usb_devices: [UsbDeviceInfo]`, `usb_mtp_ready: Bool`, `usb_album_ready: Bool?`, `ftp_ip: String`, `ftp_port: Int`, `ftp_ready: Bool`
- **RomTitleEntry**  `title_id: String`, `type: String`, `version: Int`, `ncas: [String]`
- **RestorePlan**  `cur_dist: Int`, `orig_dist: Int`, `cur_kg: Int`, `orig_kg: Int`, `summary: String`
- **RomInspectItem**  `path: String`, `filename: String`, `size: Int64`, `format: String`, `game_name: String`, `display_version: String?`, `primary_title_id: String`, `primary_version: Int`, `primary_kind: String`, `has_ticket: Bool?`, `has_cart_dist: Bool?`, `rsa_status: String?`, `restore_plan: RestorePlan?`, `can_normalize: Bool?`, `status: String`, `verdict: String`, `issues: [String]`, `warnings: [String]`, `titles: [RomTitleEntry]`, `recommended_name: String`, `push_rank: Int?`
- **InspectResponse**  `ok: Bool`, `items: [RomInspectItem]`
- **RenameResponse**  `ok: Bool`, `old_path: String`, `new_path: String`, `new_name: String`
- **SplitOutputItem**  `path: String`, `name: String`, `type: String`, `size: Int64`, `inspect: RomInspectItem`, `restored_sig_valid: Bool?`, `all_bit_exact: Bool?`
- **HomeGameEntry**  `ini_file: String`, `name: String?`, `id: String?`, `display_version: String?`, `bytes: String?`, `storage: String?`, `dlc_count: Int`
- **RemoteFileEntry**  `name: String`, `is_dir: Bool`, `size: Int64`
- **SwitchOverviewResponse**  `ok: Bool`, `homes: [HomeGameEntry]`, `nsp_leftovers: [RemoteFileEntry]`
- **StorePackage**  `name: String`, `title: String`, `orig_title: String?`, `author: String`, `description: String`, `orig_description: String?`, `version: String`, `category: String`, `asset: String`, `target: String`, `size: Int64`, `published: String`, `published_ts: Int64?`, `url: String`, `icon: String`, `changelog: String`, `depends: [String]`, `is_system: Bool`, `can_install: Bool`, `is_favorite: Bool`, `installed: Bool`, `installed_version: String`, `sd_path: String`, `state: String`, `is_plugin: Bool?`, `plugin_running: Bool?`
- **StoreCatalogResponse**  `ok: Bool`, `ftp_connected: Bool`, `total_count: Int`, `cache_bytes: Int64`, `cache_files: Int`, `items: [StorePackage]`
- **StorePreviewFile**  `path: String`, `size: Int64`, `action: String`
- **StoreUninstallResponse**  `ok: Bool`, `name: String`, `deleted: [String]`
- **StoreCacheClearResponse**  `ok: Bool`, `freed_bytes: Int64`
- **FileEntry**  `name: String`, `path: String`, `is_dir: Bool`, `size: Int64`
- **FsListResponse**  `ok: Bool`, `path: String`, `entries: [FileEntry]`
- **FsReadTextResponse**  `ok: Bool`, `path: String`, `size: Int64`, `text: String`
- **BackupSnapshot**  `id: String`, `kind: String`, `title: String`, `pkg_name: String`, `version: String`, `created_at: String`, `created_ts: Int64`, `file_count: Int`, `total_bytes: Int64`, `paths: [String]`
- **BackupListResponse**  `ok: Bool`, `backup_root: String`, `configs: [BackupSnapshot]`, `rollbacks: [BackupSnapshot]`
- **AlbumItem**  `id: String`, `source: String`, `name: String`, `path: String`, `media_type: String`, `size: Int64`, `game_name: String`, `game_id: String`, `date: String`, `captured_at: String`, `timestamp: Int64`, `width: Int`, `height: Int`, `has_thumb: Bool`, `deletable: Bool`, `storage_label: String`
- **AlbumListResponse**  `ok: Bool`, `source: String`, `mode_label: String`, `storage_label: String`, `writable: Bool`, `games: [String]`, `items: [AlbumItem]`
- **StreamEvent**  `event: String?`, `ok: Bool?`, `error: String?`, `file: String?`, `name: String?`, `step: String?`, `target: String?`, `index: Int?`, `total: Int?`, `total_files: Int?`, `size: Int64?`, `pct: Double?`, `speed_mibs: Double?`, `avg_mibs: Double?`, `elapsed: Double?`, `uploaded: Int?`, `downloaded: Int?`, `local_path: String?`, `version: String?`, `outputs: [SplitOutputItem]?`, `title: String?`, `files: [StorePreviewFile]?` 或 `[String]?`、`rollback_id: String?`、`protected_skipped: Int?`, `add_count: Int?`, `replace_count: Int?`, `protect_count: Int?`, `total_bytes: Int64?`, `written: Int?`

## 流式事件

每行包含 `event`。进度事件的频率由传输速度和任务阶段决定。下表列出各命令可能发送的事件，字段组不重复列出 `event`。发生业务错误时以 `error` 结束，该次调用不再发送 `done`。

| 命令 | 事件 | 字段 |
|---|---|---|
| `split` | `split_start` | `index, total, name, type` |
| `split` | `progress` | `file, sent, total, pct` |
| `split` | `done` | `outputs` |
| `normalize` | `start` | `file, step` |
| `normalize` | `progress` | `file, sent, total, pct, step` |
| `normalize` | `progress` | `file, pct, step` |
| `normalize` | `done` | `ok, outputs` |
| `normalize` | `split_start` | `index, total, name, type` |
| `normalize` | `progress` | `file, sent, total, pct` |
| `push` | `start` | `target, free_bytes, total_files, total_bytes, queue` |
| `push` | `file_start` | `index, total, file, size` |
| `push` | `progress` | `file, sent, total, pct, speed_mibs, elapsed` |
| `push` | `waiting_ok` | `file` |
| `push` | `file_done` | `file, size, elapsed, avg_mibs` |
| `push` | `done` | `ok, count` |
| `fs-upload` | `start` | `total_files, total_bytes, skipped` |
| `fs-upload` | `progress` | `file, index, total_files, pct, speed_mibs` |
| `fs-upload` | `done` | `ok, uploaded, total_bytes` |
| `fs-download` | `start` | `total_files, total_bytes` |
| `fs-download` | `progress` | `file, index, total_files, pct, speed_mibs` |
| `fs-download` | `done` | `ok, downloaded, local_path, total_bytes` |
| `upload-mod` | `start` | `remote_root, total_files, total_bytes, skipped_junk` |
| `upload-mod` | `progress` | `index, total_files, file, sent, total, pct` |
| `upload-mod` | `done` | `ok, uploaded, skipped_junk, remote_root` |
| `store-uninstall` | `progress` | `step, pct`，仅在需要下载资源时发送 |
| `store-preview` | `progress` | `step, pct` |
| `store-preview` | `done` | `ok, name, title, version, sha256, from_cache, ftp_connected, files, add_count, replace_count, protect_count, total_bytes` |
| `store-install` | `progress` | `step, pct` |
| `store-install` | `done` | `ok, name, version, written, protected_skipped, rollback_id, files` |
| `backup-config` | `progress` | `step, pct` |
| `backup-config` | `done` | `ok, id, written, total_bytes` |
| `backup-restore` | `progress` | `step, pct` |
| `backup-restore` | `done` | `ok, id, written, total_bytes` |
| `album-thumbs` | `progress` | `index, total_files, pct, file, local_path` |
| `album-thumbs` | `done` | `ok, downloaded, total_files` |
| `album-fetch` | `progress` | `file, pct, speed_mibs` |
| `album-fetch` | `done` | `ok, downloaded, local_path, total_bytes` |
| `album-export` | `start` | `total_files, total_bytes` |
| `album-export` | `progress` | `index, total_files, file, pct, speed_mibs` |
| `album-export` | `done` | `ok, downloaded, local_path, total_bytes` |

## 响应扩展字段

成功的普通响应包含 `ok: true`。除 Swift 必需字段外，CLI 还保留下列信息。

- `inspect` 根据文件格式返回 `ascii_name, ticket_count, cert_count, rsa_detail, restorable_with_dist1, titledb_name, latest_official_ver, multi_content, has_bundled_dlc`。标题项还可能包含 `other_id` 或 `display_version`。
- `split` 和 `normalize` 的输出项可带 `restored_dist1`。XCI 复检的 `verified_ncas` 列出每项的 `name, sha256, bit_exact`。
- `push` 的 `queue` 条目包含 `local, remote, size`。
- `device-status` 返回 `ftp_welcome`。`home-list` 返回 `mod_tids, sig_status`。`clean-nsp` 返回 `deleted, remaining`。
- `fs-mkdir` 返回 `path`，`fs-rename` 返回 `old_path, new_path`，`fs-delete` 返回 `path, deleted`，`fs-write-text` 返回 `path, size`。
- `store-catalog` 返回 `plugin_status`，包条目还包括 `asset_type, sha256, download_url, is_cached, has_receipt`。已安装的插件根据扫描时读取的 `/kaihen/plugin-status.txt` 设置 `plugin_running`，普通应用不显示运行状态。
- `store-preview` 的文件项包含 `remote_size`。`store-uninstall` 另含 `nro_only`，`store-favorite` 返回 `name, is_favorite`，`store-clear-cache` 另含 `removed_files`。
- `backup-delete` 的 `deleted` 是备份 ID。`backup-list` 返回摘要及 `paths`。本地清单额外保存 `pkg_title` 和 `files`，文件条目包含 `remote_path, rel_path, size, sha256`。

## 兼容处理

- 缺文件、缺密钥或文件头异常时，错误项补齐 `RomInspectItem` 的必填字段，保留 `status`、`verdict`、`issues`。
- NUP 的标题项返回空数组 `ncas`。整数版本只取文件名 `[v数字]`，尾部点分版本仅供展示。
- split 的 done 没有 ok，Swift 允许缺失。push 还消费 file_start、waiting_ok、file_done，split 消费 split_start。
- store-install 的 done.files 是路径字符串数组，store-preview 的 done.files 是对象数组。Swift 在同一线字段上分别解码，通过 writtenPaths 和 files 读取。额外解码 `rollback_id: String?` 和 `protected_skipped: Int?`。
- 只有源项目需要修复并且输出程序签名复检通过时才提示签名已修复。仅做拆分时提示规范化完成。
- store-uninstall 由 runJSON 消费，即使下载资源时有进度行也只解析最后一行。
