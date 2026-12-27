import Foundation

enum SidebarTab: String, CaseIterable, Identifiable {
    case install = "安装游戏"
    case split = "拆包"
    case gamesMod = "游戏与 Mod"
    case store = "软件商店"
    case album = "相册"
    case files = "文件管理"
    case backup = "备份"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .install: return "square.and.arrow.down"
        case .split: return "square.split.2x2"
        case .gamesMod: return "gamecontroller"
        case .store: return "bag"
        case .album: return "photo.on.rectangle.angled"
        case .files: return "folder"
        case .backup: return "archivebox"
        }
    }
}

enum AlbumMediaFilter: String, CaseIterable, Identifiable {
    case all = "all"
    case photo = "photo"
    case video = "video"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .all: return "全部"
        case .photo: return "照片"
        case .video: return "视频"
        }
    }
}

enum AlbumOrganizeMode: String, CaseIterable, Identifiable {
    case date = "date"
    case game = "game"
    case flat = "flat"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .date: return "按日期"
        case .game: return "按游戏"
        case .flat: return "平铺"
        }
    }
}

enum StoreSubTab: String, CaseIterable, Identifiable {
    case discover = "发现"
    case installed = "已安装"
    var id: String { rawValue }
}

enum StoreSortOrder: String, CaseIterable, Identifiable {
    case newest = "最新更新"
    case oldest = "最早发布"
    case name = "名称"
    case size = "体积"
    var id: String { rawValue }
}

enum StoreCategoryFilter: String, CaseIterable, Identifiable {
    case all = "全部"
    case favorite = "收藏"
    case game = "游戏"
    case app = "应用"
    case uti = "工具"
    case sys = "系统"

    var id: String { rawValue }

    var code: String? {
        switch self {
        case .all, .favorite: return nil
        case .game: return "game"
        case .app: return "app"
        case .uti: return "uti"
        case .sys: return "sys"
        }
    }
}

enum PushTarget: String, CaseIterable, Identifiable {
    case nand = "nand"
    case sd = "sd"
    case mtpNsp = "mtp_nsp"
    case ftpNsp = "ftp_nsp"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .nand: return "SeedSwap USB（机身存储）"
        case .sd: return "SeedSwap USB（TF 卡）"
        case .mtpNsp: return "USB MTP（SD 待装目录）"
        case .ftpNsp: return "无线 FTP（SD 待装目录）"
        }
    }

    var requiresUSB: Bool {
        switch self {
        case .nand, .sd, .mtpNsp: return true
        case .ftpNsp: return false
        }
    }

    var isToSdNspFolder: Bool {
        switch self {
        case .mtpNsp, .ftpNsp: return true
        case .nand, .sd: return false
        }
    }

    var actionTitle: String {
        isToSdNspFolder ? "传至 SD 目录" : "安装到桌面"
    }

    var connectHint: String {
        switch self {
        case .nand, .sd:
            return "请插线并在主机打开 SeedSwap → USB → 按 A"
        case .mtpNsp:
            return "请插线并在主机打开 Sphaira MTP 或 OunceMTP"
        case .ftpNsp:
            return "未连接到主机 FTP"
        }
    }
}

struct UsbDeviceInfo: Codable, Hashable {
    let vid: String
    let pid: String
    let mode: String
}

struct UsbProbeResponse: Codable {
    let ok: Bool
    let usbDevices: [UsbDeviceInfo]
    let usbMtpReady: Bool
    let usbAlbumReady: Bool?

    enum CodingKeys: String, CodingKey {
        case ok
        case usbDevices = "usb_devices"
        case usbMtpReady = "usb_mtp_ready"
        case usbAlbumReady = "usb_album_ready"
    }
}

struct DeviceStatusResponse: Codable {
    let ok: Bool
    let keysFound: Bool
    let keysPath: String
    let usbDevices: [UsbDeviceInfo]
    let usbMtpReady: Bool
    let usbAlbumReady: Bool?
    let ftpIp: String
    let ftpPort: Int
    let ftpReady: Bool

    enum CodingKeys: String, CodingKey {
        case ok
        case keysFound = "keys_found"
        case keysPath = "keys_path"
        case usbDevices = "usb_devices"
        case usbMtpReady = "usb_mtp_ready"
        case usbAlbumReady = "usb_album_ready"
        case ftpIp = "ftp_ip"
        case ftpPort = "ftp_port"
        case ftpReady = "ftp_ready"
    }
}

struct RomTitleEntry: Codable, Identifiable, Hashable {
    let titleId: String
    let type: String
    let version: Int
    let ncas: [String]

    var id: String { "\(titleId)-\(type)-\(version)" }

    enum CodingKeys: String, CodingKey {
        case titleId = "title_id"
        case type, version, ncas
    }

    var typeLabel: String {
        switch type {
        case "Application": return "本体"
        case "Patch": return "补丁"
        case "AddOnContent": return "DLC"
        default: return type
        }
    }
}

struct RestorePlan: Codable, Hashable {
    let curDist: Int
    let origDist: Int
    let curKg: Int
    let origKg: Int
    let summary: String

    enum CodingKeys: String, CodingKey {
        case curDist = "cur_dist"
        case origDist = "orig_dist"
        case curKg = "cur_kg"
        case origKg = "orig_kg"
        case summary
    }
}

struct RomInspectItem: Codable, Identifiable, Hashable {
    let path: String
    let filename: String
    let size: Int64
    let format: String
    let gameName: String
    let displayVersion: String?
    let primaryTitleId: String
    let primaryVersion: Int
    let primaryKind: String
    let hasTicket: Bool?
    let hasCartDist: Bool?
    let rsaStatus: String?
    let restorePlan: RestorePlan?
    let canNormalize: Bool?
    let status: String
    let verdict: String
    let issues: [String]
    let warnings: [String]
    let titles: [RomTitleEntry]
    let recommendedName: String
    let pushRank: Int?

    var id: String { path }

    enum CodingKeys: String, CodingKey {
        case path, filename, size, format
        case gameName = "game_name"
        case displayVersion = "display_version"
        case primaryTitleId = "primary_title_id"
        case primaryVersion = "primary_version"
        case primaryKind = "primary_kind"
        case hasTicket = "has_ticket"
        case hasCartDist = "has_cart_dist"
        case rsaStatus = "rsa_status"
        case restorePlan = "restore_plan"
        case canNormalize = "can_normalize"
        case status, verdict, issues, warnings, titles
        case recommendedName = "recommended_name"
        case pushRank = "push_rank"
    }

    var kindLabel: String {
        switch primaryKind {
        case "Application": return "本体"
        case "Patch": return "补丁"
        case "AddOnContent": return "DLC"
        default: return primaryKind
        }
    }

    var needsRename: Bool {
        filename != recommendedName && !recommendedName.isEmpty
    }

    func verifiedRestoration(in outputs: [SplitOutputItem]) -> Bool {
        guard rsaStatus == "restorable",
              outputs.contains(where: { $0.inspect.rsaStatus == "valid" }) else { return false }
        return outputs.allSatisfy { output in
            guard output.inspect.status != "error", output.allBitExact != false else { return false }
            // A bundled DLC may contain no Program NCA to verify.
            return output.inspect.rsaStatus == "none"
                || (output.inspect.rsaStatus == "valid" && output.restoredSigValid == true)
        }
    }
}

struct InspectResponse: Codable {
    let ok: Bool
    let items: [RomInspectItem]
}

struct RenameResponse: Codable {
    let ok: Bool
    let oldPath: String
    let newPath: String
    let newName: String

    enum CodingKeys: String, CodingKey {
        case ok
        case oldPath = "old_path"
        case newPath = "new_path"
        case newName = "new_name"
    }
}

struct SplitOutputItem: Codable, Identifiable {
    let path: String
    let name: String
    let type: String
    let size: Int64
    let inspect: RomInspectItem
    let restoredSigValid: Bool?
    let allBitExact: Bool?

    enum CodingKeys: String, CodingKey {
        case path, name, type, size, inspect
        case restoredSigValid = "restored_sig_valid"
        case allBitExact = "all_bit_exact"
    }

    var id: String { path }
}

struct HomeGameEntry: Codable, Identifiable {
    let iniFile: String
    let name: String?
    let idHex: String?
    let displayVersion: String?
    let bytes: String?
    let storage: String?
    let dlcCount: Int

    var id: String { iniFile }

    enum CodingKeys: String, CodingKey {
        case iniFile = "ini_file"
        case name
        case idHex = "id"
        case displayVersion = "display_version"
        case bytes, storage
        case dlcCount = "dlc_count"
    }

    var titleId: String {
        if let idHex, !idHex.isEmpty { return idHex }
        return iniFile.replacingOccurrences(of: ".ini", with: "")
    }

    var byteCount: Int64 {
        Int64(bytes ?? "") ?? 0
    }
}

struct RemoteFileEntry: Codable, Identifiable {
    let name: String
    let isDir: Bool
    let size: Int64

    var id: String { name }

    enum CodingKeys: String, CodingKey {
        case name
        case isDir = "is_dir"
        case size
    }
}

struct SwitchOverviewResponse: Codable {
    let ok: Bool
    let homes: [HomeGameEntry]
    let nspLeftovers: [RemoteFileEntry]

    enum CodingKeys: String, CodingKey {
        case ok, homes
        case nspLeftovers = "nsp_leftovers"
    }
}

struct StorePackage: Codable, Identifiable, Hashable {
    let name: String
    let title: String
    let origTitle: String?
    let author: String
    let description: String
    let origDescription: String?
    let version: String
    let category: String
    let asset: String
    let target: String
    let size: Int64
    let published: String
    let publishedTs: Int64?
    let url: String
    let icon: String
    let changelog: String
    let depends: [String]
    let isSystem: Bool
    let canInstall: Bool
    var isFavorite: Bool
    let installed: Bool
    let installedVersion: String
    let sdPath: String
    let state: String
    let isPlugin: Bool?
    let pluginRunning: Bool?

    var id: String { name }

    enum CardAction {
        case download, manualUpdate, install, update, installed
    }

    var cardAction: CardAction {
        let manual = isSystem || !canInstall
        guard installed else { return manual ? .download : .install }
        guard state == "update_available" else { return .installed }
        return manual ? .manualUpdate : .update
    }

    enum CodingKeys: String, CodingKey {
        case name, title, author, description, version, category, asset, target, size, published, url, icon, changelog, depends, installed, state
        case publishedTs = "published_ts"
        case origTitle = "orig_title"
        case origDescription = "orig_description"
        case isSystem = "is_system"
        case canInstall = "can_install"
        case isFavorite = "is_favorite"
        case installedVersion = "installed_version"
        case sdPath = "sd_path"
        case isPlugin = "is_plugin"
        case pluginRunning = "plugin_running"
    }

    var categoryLabel: String {
        switch category {
        case "game": return "游戏"
        case "app": return "应用"
        case "uti": return "工具"
        case "sys": return "系统"
        default: return category
        }
    }
}

struct StoreCatalogResponse: Codable {
    let ok: Bool
    let ftpConnected: Bool
    let totalCount: Int
    let cacheBytes: Int64
    let cacheFiles: Int
    let items: [StorePackage]

    enum CodingKeys: String, CodingKey {
        case ok, items
        case ftpConnected = "ftp_connected"
        case totalCount = "total_count"
        case cacheBytes = "cache_bytes"
        case cacheFiles = "cache_files"
    }
}

struct StorePreviewFile: Codable, Identifiable {
    let path: String
    let size: Int64
    let action: String

    var id: String { path }
}

struct StorePreviewResult: Identifiable {
    let name: String
    let title: String
    let version: String
    let files: [StorePreviewFile]
    let addCount: Int
    let replaceCount: Int
    let protectCount: Int
    let totalBytes: Int64

    var id: String { name }
}

struct StoreUninstallResponse: Codable {
    let ok: Bool
    let name: String
    let deleted: [String]
}

struct StoreCacheClearResponse: Codable {
    let ok: Bool
    let freedBytes: Int64

    enum CodingKeys: String, CodingKey {
        case ok
        case freedBytes = "freed_bytes"
    }
}

struct FileEntry: Codable, Identifiable, Hashable {
    let name: String
    let path: String
    let isDir: Bool
    let size: Int64

    var id: String { path }

    enum CodingKeys: String, CodingKey {
        case name, path, size
        case isDir = "is_dir"
    }

    var isTextEditable: Bool {
        if isDir || size > 524_288 { return false }
        let ext = (name as NSString).pathExtension.lowercased()
        return ["txt", "ini", "json", "cfg", "conf", "log", "toml", "yaml", "yml", "md", "xml"].contains(ext)
    }
}

struct FsListResponse: Codable {
    let ok: Bool
    let path: String
    let entries: [FileEntry]
}

struct FsReadTextResponse: Codable {
    let ok: Bool
    let path: String
    let size: Int64
    let text: String
}

struct FsQuickJump: Identifiable, Hashable {
    let title: String
    let path: String
    var id: String { path }

    static let presets: [FsQuickJump] = [
        FsQuickJump(title: "根目录", path: "/"),
        FsQuickJump(title: "kaihen", path: "/kaihen"),
        FsQuickJump(title: "插件", path: "/kaihen/plugins"),
        FsQuickJump(title: "自制软件", path: "/switch"),
        FsQuickJump(title: "Mod", path: "/kaihen/contents"),
        FsQuickJump(title: "存档", path: "/JKSV"),
        FsQuickJump(title: "配置", path: "/config"),
        FsQuickJump(title: "待装包", path: "/switch/seedswap/nsp"),
    ]
}

struct AlbumItem: Codable, Identifiable, Hashable {
    let id: String
    let source: String
    let name: String
    let path: String
    let mediaType: String
    let size: Int64
    let gameName: String
    let gameId: String
    let date: String
    let capturedAt: String
    let timestamp: Int64
    let width: Int
    let height: Int
    let hasThumb: Bool
    let deletable: Bool
    let storageLabel: String

    enum CodingKeys: String, CodingKey {
        case id, source, name, path, size, date, timestamp, width, height, deletable
        case mediaType = "media_type"
        case gameName = "game_name"
        case gameId = "game_id"
        case capturedAt = "captured_at"
        case hasThumb = "has_thumb"
        case storageLabel = "storage_label"
    }

    var isVideo: Bool { mediaType == "video" }

    var resolutionText: String? {
        guard width > 0 && height > 0 else { return nil }
        return "\(width)×\(height)"
    }

    var displaySubtitle: String {
        if !gameName.isEmpty { return gameName }
        if !date.isEmpty { return date }
        return storageLabel
    }
}

struct AlbumListResponse: Codable {
    let ok: Bool
    let source: String
    let modeLabel: String
    let storageLabel: String
    let writable: Bool
    let games: [String]
    let items: [AlbumItem]

    enum CodingKeys: String, CodingKey {
        case ok, source, writable, games, items
        case modeLabel = "mode_label"
        case storageLabel = "storage_label"
    }
}

struct BackupSnapshot: Codable, Identifiable, Hashable {
    let id: String
    let kind: String
    let title: String
    let pkgName: String
    let version: String
    let createdAt: String
    let createdTs: Int64
    let fileCount: Int
    let totalBytes: Int64
    let paths: [String]

    enum CodingKeys: String, CodingKey {
        case id, kind, title, version, paths
        case pkgName = "pkg_name"
        case createdAt = "created_at"
        case createdTs = "created_ts"
        case fileCount = "file_count"
        case totalBytes = "total_bytes"
    }
}

struct BackupListResponse: Codable {
    let ok: Bool
    let backupRoot: String
    let configs: [BackupSnapshot]
    let rollbacks: [BackupSnapshot]

    enum CodingKeys: String, CodingKey {
        case ok, configs, rollbacks
        case backupRoot = "backup_root"
    }
}

struct StreamEvent: Codable {
    // store-preview sends file descriptions, store-install sends written paths.
    private enum StoreFiles: Codable {
        case preview([StorePreviewFile])
        case written([String])

        init(from decoder: Decoder) throws {
            let value = try decoder.singleValueContainer()
            if let paths = try? value.decode([String].self) {
                self = .written(paths)
            } else {
                self = .preview(try value.decode([StorePreviewFile].self))
            }
        }

        func encode(to encoder: Encoder) throws {
            var value = encoder.singleValueContainer()
            switch self {
            case .preview(let items): try value.encode(items)
            case .written(let paths): try value.encode(paths)
            }
        }
    }

    let event: String?
    let ok: Bool?
    let error: String?
    let file: String?
    let name: String?
    let step: String?
    let target: String?
    let index: Int?
    let total: Int?
    let totalFiles: Int?
    let size: Int64?
    let pct: Double?
    let speedMibs: Double?
    let avgMibs: Double?
    let elapsed: Double?
    let uploaded: Int?
    let downloaded: Int?
    let localPath: String?
    let version: String?
    let outputs: [SplitOutputItem]?
    let title: String?
    private let storeFiles: StoreFiles?
    var files: [StorePreviewFile]? {
        if case .preview(let items) = storeFiles { return items }
        if case .written(let paths) = storeFiles, paths.isEmpty, written == nil { return [] }
        return nil
    }
    var writtenPaths: [String]? {
        if case .written(let paths) = storeFiles, written != nil { return paths }
        return nil
    }
    let rollbackId: String?
    let protectedSkipped: Int?
    let addCount: Int?
    let replaceCount: Int?
    let protectCount: Int?
    let totalBytes: Int64?
    let written: Int?

    enum CodingKeys: String, CodingKey {
        case event, ok, error, file, name, step, target, index, total, size, pct, elapsed, uploaded, downloaded, version, outputs, title, written
        case storeFiles = "files"
        case rollbackId = "rollback_id"
        case protectedSkipped = "protected_skipped"
        case localPath = "local_path"
        case totalFiles = "total_files"
        case speedMibs = "speed_mibs"
        case avgMibs = "avg_mibs"
        case addCount = "add_count"
        case replaceCount = "replace_count"
        case protectCount = "protect_count"
        case totalBytes = "total_bytes"
    }
}

func formatBytes(_ bytes: Int64) -> String {
    if bytes <= 0 { return "0 B" }
    let units = ["B", "KiB", "MiB", "GiB", "TiB"]
    var val = Double(bytes)
    var idx = 0
    while val >= 1024.0 && idx < units.count - 1 {
        val /= 1024.0
        idx += 1
    }
    if idx == 0 { return "\(bytes) B" }
    return String(format: "%.2f %@", val, units[idx])
}
