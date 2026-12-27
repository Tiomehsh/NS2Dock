import AppKit
import AVFoundation
import CryptoKit
import Foundation
import SwiftUI

@MainActor
final class AppState: ObservableObject {
    @Published var selectedTab: SidebarTab = .install

    // Settings
    @Published var switchIP: String = UserDefaults.standard.string(forKey: "switchIP") ?? "" {
        didSet { UserDefaults.standard.set(switchIP, forKey: "switchIP") }
    }
    @Published var ftpPort: Int = {
        let p = UserDefaults.standard.integer(forKey: "ftpPort")
        return p > 0 ? p : 5000
    }() {
        didSet { UserDefaults.standard.set(ftpPort, forKey: "ftpPort") }
    }
    @Published var keysPath: String = UserDefaults.standard.string(forKey: "keysPath") ?? "" {
        didSet { UserDefaults.standard.set(keysPath, forKey: "keysPath") }
    }

    // Connection status
    @Published var deviceStatus: DeviceStatusResponse?
    @Published var isCheckingDevice = false
    @Published var usbMtpReadyLive = false
    @Published var usbAlbumReadyLive = false
    @Published var ftpReadyLive = false

    private var usbMonitorTask: Task<Void, Never>?
    private var lastAutoFtpCheck: Date = .distantPast

    // Tab 1: Install
    @Published var romQueue: [RomInspectItem] = []
    @Published var isInspecting = false
    @Published var isNormalizing = false
    @Published var normalizeProgress: Double = 0
    @Published var normalizeStatusText = ""
    @Published var pushTarget: PushTarget = .nand
    @Published var forcePush = false
    @Published var isPushing = false
    @Published var pushProgress: Double = 0
    @Published var pushStatusText = ""
    @Published var pushLogLines: [String] = []

    // Tab 2: Split
    @Published var splitSource: RomInspectItem?
    @Published var splitOutDir: String = (NSHomeDirectory() as NSString).appendingPathComponent("Downloads/NS2拆包输出")
    @Published var restoreCartDist = false
    @Published var isSplitting = false
    @Published var splitProgress: Double = 0
    @Published var splitStatusText = ""
    @Published var splitOutputs: [SplitOutputItem] = []

    // Tab 3: Games & Mod
    @Published var switchOverview: SwitchOverviewResponse?
    @Published var isLoadingOverview = false
    @Published var selectedModTid = ""
    @Published var modLocalDir = ""
    @Published var isUploadingMod = false
    @Published var modProgress: Double = 0
    @Published var modStatusText = ""

    // Tab 4: Store
    @Published var storeSubTab: StoreSubTab = .discover
    @Published var storeSearchText = ""
    @Published var storeCategory: StoreCategoryFilter = .all
    @Published var storeSort: StoreSortOrder = .newest
    @Published var storePackages: [StorePackage] = []
    @Published var storeCacheBytes: Int64 = 0
    @Published var storeCacheFiles: Int = 0
    @Published var storeFtpScanned = false
    @Published var isLoadingStore = false
    @Published var storeBusyPkg: String?
    @Published var storeProgress: Double = 0
    @Published var storeStepText = ""
    @Published var pendingStorePreview: StorePreviewResult?
    @Published var overwriteConfigsOnInstall = false

    // Tab 5: Album (USB Photos & Videos)
    @Published var albumActiveSource = ""
    @Published var albumModeLabel = ""
    @Published var albumStorageLabel = ""
    @Published var albumWritable = false
    @Published var albumItems: [AlbumItem] = []
    @Published var albumGames: [String] = []
    @Published var albumMediaFilter: AlbumMediaFilter = .all
    @Published var albumGameFilter = ""
    @Published var albumSearchText = ""
    @Published var albumSelectedIds: Set<String> = []
    @Published var albumThumbPaths: [String: String] = [:]
    @Published var albumLoadedOnce = false
    @Published var isLoadingAlbum = false
    @Published var isSyncingAlbumThumbs = false
    @Published var isAlbumBusy = false
    @Published var albumProgress: Double = 0
    @Published var albumStatusText = ""
    @Published var albumErrorText: String?
    @Published var albumOrganizeMode: AlbumOrganizeMode = .game
    @Published var albumPreviewItem: AlbumItem?
    @Published var albumPreviewLocalURL: URL?
    @Published var isLoadingAlbumPreview = false
    @Published var albumPreviewProgress: Double = 0
    @Published var albumPreviewStatusText = ""

    // Tab 6: File Manager
    @Published var fsCurrentPath: String = "/"
    @Published var fsEntries: [FileEntry] = []
    @Published var fsFilterText: String = ""
    @Published var fsLoadedOnce = false
    @Published var isLoadingFs = false
    @Published var isFsTransferring = false
    @Published var fsProgress: Double = 0
    @Published var fsStatusText = ""
    @Published var fsEditingPath: String?
    @Published var fsEditingName = ""
    @Published var fsEditingText = ""
    @Published var isSavingFsText = false

    // Tab 6: Backup & Rollback
    @Published var backupRoot = ""
    @Published var configBackups: [BackupSnapshot] = []
    @Published var rollbackBackups: [BackupSnapshot] = []
    @Published var isLoadingBackups = false
    @Published var isBackupBusy = false
    @Published var backupProgress: Double = 0
    @Published var backupStatusText = ""

    // Feedback
    @Published var alertMessage: String?
    @Published var toastMessage: String?

    private let runner = EngineRunner()
    private let albumThumbRunner = EngineRunner()
    private var albumThumbTask: Task<Void, Never>?

    func bootstrap() {
        startUsbMonitor()
        Task {
            await refreshDeviceStatus()
            await loadStoreCatalog(forceRefresh: false, scanSD: ftpReadyLive)
        }
    }

    func onAppBecameActive() {
        if Date().timeIntervalSince(lastAutoFtpCheck) < 2.5 { return }
        if isPushing || isUploadingMod || storeBusyPkg != nil || isLoadingOverview || isLoadingStore || isFsTransferring || isLoadingFs || isAlbumBusy || isLoadingAlbum || isLoadingAlbumPreview { return }
        lastAutoFtpCheck = Date()
        Task {
            let wasFtp = ftpReadyLive
            await refreshDeviceStatus()
            if !wasFtp && ftpReadyLive {
                if selectedTab == .gamesMod && switchOverview == nil {
                    loadSwitchOverview()
                } else if selectedTab == .store {
                    await loadStoreCatalog(forceRefresh: false, scanSD: true)
                } else if selectedTab == .files && !fsLoadedOnce {
                    loadFsDirectory(fsCurrentPath)
                }
            }
        }
    }

    func onTabChanged(to tab: SidebarTab) {
        if tab != .album {
            albumThumbRunner.cancelActive()
        }
        if (tab == .gamesMod || tab == .store || tab == .files || tab == .backup) && Date().timeIntervalSince(lastAutoFtpCheck) >= 2.0 {
            lastAutoFtpCheck = Date()
            Task {
                await refreshDeviceStatus()
                if tab == .store && !isLoadingStore {
                    await loadStoreCatalog(forceRefresh: false, scanSD: ftpReadyLive)
                } else if tab == .gamesMod && ftpReadyLive && switchOverview == nil && !isLoadingOverview {
                    loadSwitchOverview()
                } else if tab == .files && ftpReadyLive && !isLoadingFs {
                    loadFsDirectory(fsCurrentPath)
                } else if tab == .backup {
                    loadBackups()
                }
            }
        } else if tab == .album && usbAlbumReadyLive && !albumLoadedOnce && !isLoadingAlbum {
            loadAlbum()
        } else if tab == .files && ftpReadyLive && !fsLoadedOnce && !isLoadingFs {
            loadFsDirectory(fsCurrentPath)
        } else if tab == .backup {
            loadBackups()
        }
    }

    private func startUsbMonitor() {
        usbMonitorTask?.cancel()
        usbMonitorTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                guard let self, !Task.isCancelled else { break }
                if self.isPushing || self.isCheckingDevice || self.isLoadingAlbum || self.isAlbumBusy || self.isLoadingAlbumPreview || self.isSyncingAlbumThumbs { continue }
                if let res = try? await self.runner.runJSON(
                    UsbProbeResponse.self,
                    args: ["usb-probe"],
                    switchIP: self.switchIP,
                    ftpPort: self.ftpPort,
                    keysPath: self.keysPath
                ) {
                    if self.usbMtpReadyLive != res.usbMtpReady {
                        self.usbMtpReadyLive = res.usbMtpReady
                    }
                    let albumReady = res.usbAlbumReady ?? false
                    let wasAlbum = self.usbAlbumReadyLive
                    if wasAlbum != albumReady {
                        self.usbAlbumReadyLive = albumReady
                        if !wasAlbum && albumReady && self.selectedTab == .album && !self.isLoadingAlbum && !self.isAlbumBusy {
                            self.loadAlbum()
                        }
                    }
                }
            }
        }
    }

    func showToast(_ msg: String) {
        toastMessage = msg
        Task {
            try? await Task.sleep(nanoseconds: 3_000_000_000)
            if toastMessage == msg { toastMessage = nil }
        }
    }

    func cancelRunningTask() {
        runner.cancelActive()
    }

    // MARK: - Validation
    var hasBlockedItems: Bool {
        romQueue.contains { $0.status == "error" }
    }

    var pushHasFat32Warning: Bool {
        guard pushTarget.isToSdNspFolder else { return false }
        let fat32Max: Int64 = 4_294_967_295
        return romQueue.contains { $0.size > fat32Max }
    }

    var pushDisableReason: String? {
        if romQueue.isEmpty { return "请添加游戏包" }
        if isPushing { return "正在传输…" }
        if isNormalizing { return "正在修复签名…" }
        if isInspecting { return "正在读取…" }
        if !forcePush {
            if romQueue.contains(where: { $0.rsaStatus == "restorable" }) {
                return "请先点击卡片上的「修复签名」"
            }
            if hasBlockedItems {
                return "存在无法安装的包"
            }
        }
        if pushTarget.requiresUSB {
            if !usbMtpReadyLive { return pushTarget.connectHint }
        } else {
            if !ftpReadyLive { return "未连接到主机 FTP（端口 \(ftpPort)）" }
        }
        return nil
    }

    var isValidModTid: Bool {
        let t = selectedModTid.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t.count == 16 else { return false }
        return t.unicodeScalars.allSatisfy {
            ("0"..."9").contains($0) || ("a"..."f").contains($0) || ("A"..."F").contains($0)
        }
    }

    var isValidModDir: Bool {
        let p = modLocalDir.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !p.isEmpty else { return false }
        var isDir: ObjCBool = false
        return FileManager.default.fileExists(atPath: p, isDirectory: &isDir) && isDir.boolValue
    }

    var modUploadDisableReason: String? {
        if isUploadingMod { return "正在上传…" }
        if !ftpReadyLive { return "未连接到主机 FTP（端口 \(ftpPort)）" }
        if selectedModTid.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "请选择或输入目标游戏编号" }
        if !isValidModTid { return "游戏编号需为 16 位十六进制" }
        if modLocalDir.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "请选择 Mod 文件夹" }
        if !isValidModDir { return "所选文件夹不存在" }
        return nil
    }

    var splitDisableReason: String? {
        guard let src = splitSource else { return "请选择文件" }
        if isSplitting { return "正在拆包…" }
        if isInspecting { return "正在读取…" }
        if src.titles.isEmpty { return "未识别到可拆内容" }
        if splitOutDir.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "请指定输出目录" }
        return nil
    }

    var splitIsAlreadySingleClean: Bool {
        guard let src = splitSource else { return false }
        return src.titles.count <= 1 && src.rsaStatus == "valid" && src.status != "error"
    }

    // MARK: - Device Status
    func refreshDeviceStatus() async {
        isCheckingDevice = true
        defer { isCheckingDevice = false }
        do {
            let res = try await runner.runJSON(
                DeviceStatusResponse.self,
                args: ["device-status"],
                switchIP: switchIP,
                ftpPort: ftpPort,
                keysPath: keysPath
            )
            deviceStatus = res
            usbMtpReadyLive = res.usbMtpReady
            usbAlbumReadyLive = res.usbAlbumReady ?? false
            ftpReadyLive = res.ftpReady
        } catch {
            alertMessage = error.localizedDescription
        }
    }

    // MARK: - Tab 1: Install
    func addPathsToQueue(_ urls: [URL]) {
        let paths = urls.map { $0.path }
        guard !paths.isEmpty else { return }
        Task {
            isInspecting = true
            defer { isInspecting = false }
            do {
                let res = try await runner.runJSON(
                    InspectResponse.self,
                    args: ["inspect"] + paths,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                for item in res.items {
                    if let idx = romQueue.firstIndex(where: { $0.path == item.path }) {
                        romQueue[idx] = item
                    } else {
                        romQueue.append(item)
                    }
                }
                sortQueue()
                if res.items.isEmpty {
                    showToast("未找到可识别的游戏包")
                }
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func sortQueue() {
        romQueue.sort { a, b in
            let ra = a.pushRank ?? 0
            let rb = b.pushRank ?? 0
            if ra != rb { return ra < rb }
            return a.primaryVersion < b.primaryVersion
        }
    }

    func removeFromQueue(_ item: RomInspectItem) {
        romQueue.removeAll { $0.path == item.path }
    }

    func clearQueue() {
        romQueue.removeAll()
        pushLogLines.removeAll()
        pushProgress = 0
        pushStatusText = ""
    }

    func renameRomInPlace(_ item: RomInspectItem) {
        Task {
            do {
                let res = try await runner.runJSON(
                    RenameResponse.self,
                    args: ["rename", item.path],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                let re = try await runner.runJSON(
                    InspectResponse.self,
                    args: ["inspect", res.newPath],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                if let updated = re.items.first, let idx = romQueue.firstIndex(where: { $0.path == item.path }) {
                    romQueue[idx] = updated
                }
                showToast("已重命名为 \(res.newName)")
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func normalizeRomInQueue(_ item: RomInspectItem) {
        let srcURL = URL(fileURLWithPath: item.path)
        let parentDir = srcURL.deletingLastPathComponent().path
        let outDir = (item.filename == item.recommendedName)
            ? (parentDir as NSString).appendingPathComponent("已修复")
            : parentDir

        Task {
            isNormalizing = true
            normalizeProgress = 0
            normalizeStatusText = "正在修复 \(item.gameName)…"
            defer { isNormalizing = false }

            do {
                let last = try await runner.runStream(
                    args: ["normalize", item.path, outDir],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if let st = evt.step, !st.isEmpty {
                            self.normalizeStatusText = st
                        } else if let fn = evt.file, let pct = evt.pct {
                            self.normalizeStatusText = String(format: "%@ — %.1f%%", fn, pct)
                        }
                        if let pct = evt.pct {
                            self.normalizeProgress = min(max(pct / 100.0, 0), 1)
                        }
                    }
                }
                if let outs = last?.outputs, !outs.isEmpty {
                    romQueue.removeAll { $0.path == item.path }
                    for o in outs {
                        romQueue.removeAll { $0.path == o.inspect.path }
                        romQueue.append(o.inspect)
                    }
                    sortQueue()
                    normalizeProgress = 1.0
                    normalizeStatusText = ""
                    showToast(item.verifiedRestoration(in: outs) ? "签名已修复，可直接安装" : "规范化完成")
                }
            } catch {
                normalizeStatusText = ""
                alertMessage = error.localizedDescription
            }
        }
    }

    func pushQueueToSwitch() {
        let paths = romQueue.map { $0.path }
        guard !paths.isEmpty else { return }
        Task {
            await stopAlbumThumbSync()
            isPushing = true
            pushProgress = 0
            pushStatusText = "正在连接主机…"
            pushLogLines = []
            defer { isPushing = false }

            var args = ["push", "--storage", pushTarget.rawValue]
            if forcePush { args.append("--force") }
            args.append(contentsOf: paths)

            do {
                _ = try await runner.runStream(
                    args: args,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        weakSelf?.handlePushEvent(evt)
                    }
                }
                pushProgress = 1.0
                pushStatusText = pushTarget.isToSdNspFolder ? "已传至 SD 待装目录" : "安装完成"
                showToast(pushStatusText)
                await refreshDeviceStatus()
            } catch {
                pushStatusText = ""
                alertMessage = error.localizedDescription
            }
        }
    }

    private func handlePushEvent(_ evt: StreamEvent) {
        switch evt.event {
        case "file_start":
            let fn = evt.file ?? ""
            let idx = evt.index ?? 1
            let tot = evt.total ?? 1
            pushProgress = 0
            pushStatusText = "[\(idx)/\(tot)] \(fn)"
            pushLogLines.append("开始传输 \(fn)（\(formatBytes(evt.size ?? 0))）")
        case "progress":
            let pct = (evt.pct ?? 0) / 100.0
            let spd = evt.speedMibs ?? 0
            let fn = evt.file ?? ""
            pushProgress = min(max(pct, 0), 1)
            pushStatusText = String(format: "%@ — %.1f%%（%.1f MiB/s）", fn, evt.pct ?? 0, spd)
        case "waiting_ok":
            pushProgress = 0.99
            pushStatusText = "等待主机写入确认…"
        case "file_done":
            let fn = evt.file ?? ""
            let spd = evt.avgMibs ?? 0
            let el = evt.elapsed ?? 0
            pushLogLines.append(String(format: "完成 %@（%.1fs，%.1f MiB/s）", fn, el, spd))
        default:
            break
        }
    }

    // MARK: - Tab 2: Split
    func selectSplitSource(_ url: URL) {
        Task {
            isInspecting = true
            defer { isInspecting = false }
            do {
                let res = try await runner.runJSON(
                    InspectResponse.self,
                    args: ["inspect", url.path],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                splitSource = res.items.first
                splitOutputs = []
                splitProgress = 0
                splitStatusText = ""
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func runSplit() {
        guard let src = splitSource else { return }
        Task {
            isSplitting = true
            splitProgress = 0
            splitOutputs = []
            splitStatusText = "正在拆包…"
            defer { isSplitting = false }

            var args = ["split", src.path, splitOutDir]
            if restoreCartDist { args.append("--restore-cart-dist") }

            do {
                let last = try await runner.runStream(
                    args: args,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        switch evt.event {
                        case "split_start":
                            self.splitStatusText = "[\(evt.index ?? 1)/\(evt.total ?? 1)] \(evt.name ?? "")"
                            self.splitProgress = 0
                        case "progress":
                            self.splitProgress = min(max((evt.pct ?? 0) / 100.0, 0), 1)
                            self.splitStatusText = String(format: "%@ — %.1f%%", evt.file ?? "", evt.pct ?? 0)
                        case "done":
                            if let outs = evt.outputs { self.splitOutputs = outs }
                        default:
                            break
                        }
                    }
                }
                if let outs = last?.outputs { splitOutputs = outs }
                splitProgress = 1.0
                splitStatusText = ""
                showToast("拆包完成（\(splitOutputs.count) 个文件）")
            } catch {
                splitStatusText = ""
                alertMessage = error.localizedDescription
            }
        }
    }

    func sendSplitOutputsToQueue() {
        addPathsToQueue(splitOutputs.map { URL(fileURLWithPath: $0.path) })
        selectedTab = .install
    }

    // MARK: - Tab 3: Games & Mod
    func loadSwitchOverview() {
        Task {
            isLoadingOverview = true
            defer { isLoadingOverview = false }
            do {
                let res = try await runner.runJSON(
                    SwitchOverviewResponse.self,
                    args: ["home-list"],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                switchOverview = res
                if selectedModTid.isEmpty, let first = res.homes.first {
                    selectedModTid = first.titleId
                }
                await refreshDeviceStatus()
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func cleanNspLeftovers(_ names: [String]) {
        guard !names.isEmpty else { return }
        Task {
            isLoadingOverview = true
            defer { isLoadingOverview = false }
            do {
                _ = try await runner.runJSON(
                    StreamEvent.self,
                    args: ["clean-nsp"] + names,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("已删除 \(names.count) 个文件")
                loadSwitchOverview()
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func uploadMod() {
        let tid = selectedModTid.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !tid.isEmpty, !modLocalDir.isEmpty else { return }
        Task {
            isUploadingMod = true
            modProgress = 0
            modStatusText = "正在上传…"
            defer { isUploadingMod = false }

            do {
                let last = try await runner.runStream(
                    args: ["upload-mod", tid, modLocalDir],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if evt.event == "progress" {
                            self.modProgress = min(max((evt.pct ?? 0) / 100.0, 0), 1)
                            self.modStatusText = String(format: "[%d/%d] %@ — %.1f%%", evt.index ?? 0, evt.totalFiles ?? 0, evt.file ?? "", evt.pct ?? 0)
                        }
                    }
                }
                modProgress = 1.0
                modStatusText = ""
                showToast("已上传 \(last?.uploaded ?? 0) 个文件")
            } catch {
                modStatusText = ""
                alertMessage = error.localizedDescription
            }
        }
    }

    // MARK: - Tab 4: Store
    var filteredStorePackages: [StorePackage] {
        let q = storeSearchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let matched = storePackages.filter { pkg in
            if storeCategory == .favorite && !pkg.isFavorite { return false }
            if let code = storeCategory.code, pkg.category != code { return false }
            if !q.isEmpty {
                let hay = "\(pkg.title) \(pkg.origTitle ?? "") \(pkg.name) \(pkg.author) \(pkg.description) \(pkg.origDescription ?? "")".lowercased()
                if !hay.contains(q) { return false }
            }
            return true
        }
        return matched.sorted { a, b in
            switch storeSort {
            case .newest:
                let ta = a.publishedTs ?? 0
                let tb = b.publishedTs ?? 0
                if ta != tb { return ta > tb }
                return a.title.localizedCaseInsensitiveCompare(b.title) == .orderedAscending
            case .oldest:
                let ta = a.publishedTs ?? 0
                let tb = b.publishedTs ?? 0
                if ta != tb { return ta < tb }
                return a.title.localizedCaseInsensitiveCompare(b.title) == .orderedAscending
            case .name:
                return a.title.localizedCaseInsensitiveCompare(b.title) == .orderedAscending
            case .size:
                if a.size != b.size { return a.size > b.size }
                return a.title.localizedCaseInsensitiveCompare(b.title) == .orderedAscending
            }
        }
    }

    var installedStorePackages: [StorePackage] {
        storePackages
            .filter { $0.installed }
            .sorted { a, b in
                let au = a.state == "update_available" ? 0 : 1
                let bu = b.state == "update_available" ? 0 : 1
                if au != bu { return au < bu }
                return a.title.localizedCaseInsensitiveCompare(b.title) == .orderedAscending
            }
    }

    func loadStoreCatalog(forceRefresh: Bool = false, scanSD: Bool = false) async {
        isLoadingStore = true
        defer { isLoadingStore = false }
        var args = ["store-catalog"]
        if forceRefresh { args.append("--refresh") }
        if scanSD { args.append("--scan-sd") }
        do {
            let res = try await runner.runJSON(
                StoreCatalogResponse.self,
                args: args,
                switchIP: switchIP,
                ftpPort: ftpPort,
                keysPath: keysPath
            )
            storePackages = res.items
            storeCacheBytes = res.cacheBytes
            storeCacheFiles = res.cacheFiles
            storeFtpScanned = res.ftpConnected
            if res.ftpConnected { ftpReadyLive = true }
        } catch {
            alertMessage = error.localizedDescription
        }
    }

    func previewStorePackage(_ pkg: StorePackage) {
        Task {
            storeBusyPkg = pkg.name
            storeProgress = 0.08
            storeStepText = "正在获取 \(pkg.title)…"
            overwriteConfigsOnInstall = false
            defer {
                storeBusyPkg = nil
                storeProgress = 0
                storeStepText = ""
            }
            do {
                let last = try await runner.runStream(
                    args: ["store-preview", pkg.name],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if let st = evt.step { self.storeStepText = st }
                        if let pct = evt.pct { self.storeProgress = min(max(pct / 100.0, 0), 1) }
                    }
                }
                if let last, let files = last.files {
                    pendingStorePreview = StorePreviewResult(
                        name: last.name ?? pkg.name,
                        title: last.title ?? pkg.title,
                        version: last.version ?? pkg.version,
                        files: files,
                        addCount: last.addCount ?? 0,
                        replaceCount: last.replaceCount ?? 0,
                        protectCount: last.protectCount ?? 0,
                        totalBytes: last.totalBytes ?? pkg.size
                    )
                    await loadStoreCatalog(forceRefresh: false, scanSD: ftpReadyLive)
                }
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func confirmInstallPreview() {
        guard let prev = pendingStorePreview else { return }
        let pkgName = prev.name
        let pkgTitle = prev.title
        let overwrite = overwriteConfigsOnInstall
        pendingStorePreview = nil

        Task {
            storeBusyPkg = pkgName
            storeProgress = 0.1
            storeStepText = "正在安装 \(pkgTitle)…"
            defer {
                storeBusyPkg = nil
                storeProgress = 0
                storeStepText = ""
            }
            var args = ["store-install", pkgName]
            if overwrite { args.append("--overwrite-configs") }
            do {
                _ = try await runner.runStream(
                    args: args,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if let st = evt.step { self.storeStepText = st }
                        if let pct = evt.pct { self.storeProgress = min(max(pct / 100.0, 0), 1) }
                    }
                }
                showToast("\(pkgTitle) 已安装")
                await loadStoreCatalog(forceRefresh: false, scanSD: true)
                loadBackups()
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func uninstallStorePackage(_ pkg: StorePackage, nroOnly: Bool) {
        Task {
            storeBusyPkg = pkg.name
            storeStepText = "正在卸载 \(pkg.title)…"
            defer {
                storeBusyPkg = nil
                storeStepText = ""
            }
            var args = ["store-uninstall", pkg.name]
            if nroOnly { args.append("--nro-only") }
            do {
                _ = try await runner.runJSON(
                    StoreUninstallResponse.self,
                    args: args,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("\(pkg.title) 已卸载")
                await loadStoreCatalog(forceRefresh: false, scanSD: true)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func toggleStoreFavorite(_ pkg: StorePackage) {
        let next = !pkg.isFavorite
        if let idx = storePackages.firstIndex(where: { $0.name == pkg.name }) {
            storePackages[idx].isFavorite = next
        }
        Task {
            _ = try? await runner.runJSON(
                StreamEvent.self,
                args: ["store-favorite", pkg.name, next ? "on" : "off"],
                switchIP: switchIP,
                ftpPort: ftpPort,
                keysPath: keysPath
            )
        }
    }

    func clearStoreCache() {
        Task {
            do {
                let res = try await runner.runJSON(
                    StoreCacheClearResponse.self,
                    args: ["store-clear-cache"],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("已释放 \(formatBytes(res.freedBytes))")
                await loadStoreCatalog(forceRefresh: false, scanSD: ftpReadyLive)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    // MARK: - Tab 5: File Manager
    var filteredFsEntries: [FileEntry] {
        let q = fsFilterText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if q.isEmpty { return fsEntries }
        return fsEntries.filter { $0.name.lowercased().contains(q) }
    }

    func loadFsDirectory(_ path: String? = nil, silentError: Bool = false) {
        let target = path ?? fsCurrentPath
        Task {
            isLoadingFs = true
            defer { isLoadingFs = false }
            do {
                let res = try await runner.runJSON(
                    FsListResponse.self,
                    args: ["fs-list", target],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                fsCurrentPath = res.path
                fsEntries = res.entries
                fsLoadedOnce = true
                ftpReadyLive = true
            } catch {
                if !silentError {
                    alertMessage = error.localizedDescription
                }
            }
        }
    }

    func fsGoUp() {
        guard fsCurrentPath != "/" else { return }
        let parent = (fsCurrentPath as NSString).deletingLastPathComponent
        fsFilterText = ""
        loadFsDirectory(parent.isEmpty ? "/" : parent)
    }

    func fsCreateFolder(name: String) {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !clean.contains("/"), !clean.contains("\\") else {
            alertMessage = "文件夹名称无效"
            return
        }
        let dst = fsCurrentPath == "/" ? "/\(clean)" : "\(fsCurrentPath)/\(clean)"
        Task {
            isLoadingFs = true
            defer { isLoadingFs = false }
            do {
                _ = try await runner.runJSON(
                    StreamEvent.self,
                    args: ["fs-mkdir", dst],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("已创建 \(clean)")
                loadFsDirectory(fsCurrentPath)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func fsRenameEntry(_ entry: FileEntry, newName: String) {
        let clean = newName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !clean.contains("/"), !clean.contains("\\") else {
            alertMessage = "名称无效"
            return
        }
        if clean == entry.name { return }
        let parent = (entry.path as NSString).deletingLastPathComponent
        let dst = parent == "/" ? "/\(clean)" : "\(parent)/\(clean)"
        Task {
            isLoadingFs = true
            defer { isLoadingFs = false }
            do {
                _ = try await runner.runJSON(
                    StreamEvent.self,
                    args: ["fs-rename", entry.path, dst],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("已重命名为 \(clean)")
                loadFsDirectory(fsCurrentPath)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func fsDeleteEntry(_ entry: FileEntry) {
        Task {
            isLoadingFs = true
            defer { isLoadingFs = false }
            var args = ["fs-delete", entry.path]
            if entry.isDir { args.append("--dir") }
            do {
                _ = try await runner.runJSON(
                    StreamEvent.self,
                    args: args,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("已删除 \(entry.name)")
                loadFsDirectory(fsCurrentPath)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func fsOpenTextFile(_ entry: FileEntry) {
        Task {
            isLoadingFs = true
            defer { isLoadingFs = false }
            do {
                let res = try await runner.runJSON(
                    FsReadTextResponse.self,
                    args: ["fs-read-text", entry.path],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                fsEditingName = entry.name
                fsEditingText = res.text
                fsEditingPath = res.path
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func fsSaveTextFile() {
        guard let targetPath = fsEditingPath else { return }
        let content = fsEditingText
        let fileName = fsEditingName
        Task {
            isSavingFsText = true
            defer { isSavingFsText = false }
            let tmpURL = FileManager.default.temporaryDirectory.appendingPathComponent("ns2_edit_\(UUID().uuidString).tmp")
            do {
                try content.write(to: tmpURL, atomically: true, encoding: .utf8)
                defer { try? FileManager.default.removeItem(at: tmpURL) }
                _ = try await runner.runJSON(
                    StreamEvent.self,
                    args: ["fs-write-text", targetPath, tmpURL.path],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                fsEditingPath = nil
                showToast("已保存 \(fileName)")
                loadFsDirectory(fsCurrentPath)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func fsUploadLocalURLs(_ urls: [URL]) {
        let paths = urls.map { $0.path }
        guard !paths.isEmpty else { return }
        let targetDir = fsCurrentPath
        Task {
            isFsTransferring = true
            fsProgress = 0
            fsStatusText = "正在上传到 \(targetDir)…"
            defer {
                isFsTransferring = false
                fsProgress = 0
                fsStatusText = ""
            }
            do {
                let last = try await runner.runStream(
                    args: ["fs-upload", targetDir] + paths,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if evt.event == "progress" {
                            self.fsProgress = min(max((evt.pct ?? 0) / 100.0, 0), 1)
                            let spd = evt.speedMibs ?? 0
                            self.fsStatusText = String(format: "上传 [%d/%d] %@ — %.1f%%（%.1f MiB/s）", evt.index ?? 0, evt.totalFiles ?? 0, evt.file ?? "", evt.pct ?? 0, spd)
                        }
                    }
                }
                showToast("已上传 \(last?.uploaded ?? paths.count) 个文件")
                loadFsDirectory(targetDir)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func fsDownloadEntry(_ entry: FileEntry) {
        let destURL: URL?
        if entry.isDir {
            destURL = pickDirectory(prompt: "保存到此文件夹")
        } else {
            destURL = pickSaveURL(suggestedName: entry.name)
        }
        guard let destURL else { return }

        Task {
            isFsTransferring = true
            fsProgress = 0
            fsStatusText = "正在下载 \(entry.name)…"
            defer {
                isFsTransferring = false
                fsProgress = 0
                fsStatusText = ""
            }
            var args = ["fs-download", entry.path, destURL.path]
            if entry.isDir { args.append("--dir") }
            do {
                let last = try await runner.runStream(
                    args: args,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if evt.event == "progress" {
                            self.fsProgress = min(max((evt.pct ?? 0) / 100.0, 0), 1)
                            let spd = evt.speedMibs ?? 0
                            self.fsStatusText = String(format: "下载 [%d/%d] %@ — %.1f%%（%.1f MiB/s）", evt.index ?? 0, evt.totalFiles ?? 0, evt.file ?? "", evt.pct ?? 0, spd)
                        }
                    }
                }
                showToast("已下载 \(entry.name)（\(formatBytes(last?.totalBytes ?? entry.size))）")
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    // MARK: - Tab 6: Backup & Rollback
    func loadBackups() {
        Task {
            isLoadingBackups = true
            defer { isLoadingBackups = false }
            do {
                let res = try await runner.runJSON(
                    BackupListResponse.self,
                    args: ["backup-list"],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                backupRoot = res.backupRoot
                configBackups = res.configs
                rollbackBackups = res.rollbacks
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func createConfigBackup() {
        Task {
            isBackupBusy = true
            backupProgress = 0.05
            backupStatusText = "正在备份主机配置…"
            defer {
                isBackupBusy = false
                backupProgress = 0
                backupStatusText = ""
            }
            do {
                let last = try await runner.runStream(
                    args: ["backup-config"],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if let st = evt.step { self.backupStatusText = st }
                        if let pct = evt.pct { self.backupProgress = min(max(pct / 100.0, 0), 1) }
                    }
                }
                showToast("已备份 \(last?.written ?? 0) 个配置文件")
                loadBackups()
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func restoreBackup(_ snap: BackupSnapshot) {
        Task {
            isBackupBusy = true
            backupProgress = 0.08
            backupStatusText = "正在恢复 \(snap.title)…"
            defer {
                isBackupBusy = false
                backupProgress = 0
                backupStatusText = ""
            }
            do {
                let last = try await runner.runStream(
                    args: ["backup-restore", snap.id],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if let st = evt.step { self.backupStatusText = st }
                        if let pct = evt.pct { self.backupProgress = min(max(pct / 100.0, 0), 1) }
                    }
                }
                let actionLabel = snap.kind == "rollback" ? "已回滚" : "已恢复"
                showToast("\(actionLabel) \(snap.title)（\(last?.written ?? snap.fileCount) 个文件）")
                if snap.kind == "rollback" {
                    await loadStoreCatalog(forceRefresh: false, scanSD: true)
                }
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func deleteBackup(_ snap: BackupSnapshot) {
        Task {
            do {
                _ = try await runner.runJSON(
                    StreamEvent.self,
                    args: ["backup-delete", snap.id],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                showToast("已删除 \(snap.title)")
                loadBackups()
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    // MARK: - Tab 5: Album (Photos & Videos)
    private var albumCacheRoot: URL {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base.appendingPathComponent("com.tiome.ns2romtool/album", isDirectory: true)
    }

    private var albumThumbsDir: URL {
        albumCacheRoot.appendingPathComponent("thumbs", isDirectory: true)
    }

    private var albumPreviewDir: URL {
        albumCacheRoot.appendingPathComponent("preview", isDirectory: true)
    }

    var filteredAlbumItems: [AlbumItem] {
        let q = albumSearchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return albumItems.filter { item in
            switch albumMediaFilter {
            case .all: break
            case .photo: if item.isVideo { return false }
            case .video: if !item.isVideo { return false }
            }
            if !albumGameFilter.isEmpty && item.gameName != albumGameFilter {
                return false
            }
            if !q.isEmpty {
                let matched = item.name.lowercased().contains(q)
                    || item.gameName.lowercased().contains(q)
                    || item.date.lowercased().contains(q)
                    || item.path.lowercased().contains(q)
                if !matched { return false }
            }
            return true
        }
    }

    var albumPhotoCount: Int {
        albumItems.filter { !$0.isVideo }.count
    }

    var albumVideoCount: Int {
        albumItems.filter { $0.isVideo }.count
    }

    var albumSelectedItems: [AlbumItem] {
        albumItems.filter { albumSelectedIds.contains($0.id) }
    }

    private func stableCacheKey(_ raw: String) -> String {
        let digest = SHA256.hash(data: Data(raw.utf8))
        let hex = digest.map { String(format: "%02x", $0) }.joined()
        return String(hex.prefix(24))
    }

    private func previewCacheURL(for item: AlbumItem) -> URL {
        let ext = (item.name as NSString).pathExtension.lowercased()
        let safeExt = ext.isEmpty ? (item.isVideo ? "mp4" : "jpg") : ext
        return albumPreviewDir.appendingPathComponent("\(stableCacheKey("\(item.id)|\(item.size)")).\(safeExt)")
    }

    private func existingThumbPath(for item: AlbumItem) -> String? {
        let key = stableCacheKey(item.id)
        let ext = (item.name as NSString).pathExtension.lowercased()
        var candidates = ["jpg"]
        if !ext.isEmpty && ext != "jpg" { candidates.append(ext) }
        for e in candidates {
            let p = albumThumbsDir.appendingPathComponent("\(key).\(e)").path
            if let attrs = try? FileManager.default.attributesOfItem(atPath: p),
               let size = attrs[.size] as? NSNumber,
               size.int64Value > 0 {
                return p
            }
        }
        return nil
    }

    func stopAlbumThumbSync() async {
        albumThumbRunner.cancelActive()
        if let task = albumThumbTask {
            task.cancel()
            await task.value
            albumThumbTask = nil
        }
        isSyncingAlbumThumbs = false
    }

    func loadAlbum() {
        Task {
            await stopAlbumThumbSync()
            isLoadingAlbum = true
            albumErrorText = nil
            defer { isLoadingAlbum = false }
            do {
                let res = try await runner.runJSON(
                    AlbumListResponse.self,
                    args: ["album-list"],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                )
                albumActiveSource = res.source
                albumModeLabel = res.modeLabel
                albumStorageLabel = res.storageLabel
                albumWritable = res.writable
                albumItems = res.items
                albumGames = res.games
                albumLoadedOnce = true
                albumSelectedIds = albumSelectedIds.intersection(Set(res.items.map(\.id)))
                if !albumGameFilter.isEmpty && !res.games.contains(albumGameFilter) {
                    albumGameFilter = ""
                }
                var cachedMap: [String: String] = [:]
                for item in res.items {
                    if let p = existingThumbPath(for: item) {
                        cachedMap[item.id] = p
                    }
                }
                albumThumbPaths = cachedMap
                startAlbumThumbSync(items: res.items)
            } catch {
                albumErrorText = error.localizedDescription
                albumItems = []
                albumGames = []
                albumActiveSource = ""
                albumModeLabel = ""
                albumStorageLabel = ""
                albumWritable = false
            }
        }
    }

    private func startAlbumThumbSync(items: [AlbumItem]) {
        let missing = items.filter { item in
            if albumThumbPaths[item.id] != nil { return false }
            return item.hasThumb || !item.isVideo
        }
        guard !missing.isEmpty else { return }

        let ids = Array(missing.prefix(240).map(\.id))
        let cacheDir = albumThumbsDir.path
        try? FileManager.default.createDirectory(at: albumThumbsDir, withIntermediateDirectories: true)

        albumThumbTask = Task { [weak self] in
            guard let self else { return }
            self.isSyncingAlbumThumbs = true
            defer { self.isSyncingAlbumThumbs = false }
            _ = try? await self.albumThumbRunner.runStream(
                args: ["album-thumbs", "--cache-dir", cacheDir] + ids,
                switchIP: self.switchIP,
                ftpPort: self.ftpPort,
                keysPath: self.keysPath
            ) { [weak weakSelf = self] evt in
                guard evt.event == "progress",
                      let itemId = evt.file,
                      let localPath = evt.localPath else { return }
                Task { @MainActor in
                    weakSelf?.albumThumbPaths[itemId] = localPath
                }
            }
        }
    }

    func toggleAlbumSelection(_ id: String) {
        if albumSelectedIds.contains(id) {
            albumSelectedIds.remove(id)
        } else {
            albumSelectedIds.insert(id)
        }
    }

    func selectAllFilteredAlbum() {
        albumSelectedIds = Set(filteredAlbumItems.map(\.id))
    }

    func clearAlbumSelection() {
        albumSelectedIds.removeAll()
    }

    func openAlbumPreview(_ item: AlbumItem) {
        albumPreviewItem = item
        albumPreviewLocalURL = nil
        albumPreviewProgress = 0
        albumPreviewStatusText = "正在加载…"

        let dest = previewCacheURL(for: item)
        if let attrs = try? FileManager.default.attributesOfItem(atPath: dest.path),
           let size = attrs[.size] as? NSNumber,
           size.int64Value > 0 {
            albumPreviewLocalURL = dest
            isLoadingAlbumPreview = false
            albumPreviewStatusText = ""
            if item.isVideo && albumThumbPaths[item.id] == nil {
                generateVideoThumbIfNeeded(for: item, videoURL: dest)
            }
            return
        }

        Task {
            await stopAlbumThumbSync()
            isLoadingAlbumPreview = true
            defer { isLoadingAlbumPreview = false }
            try? FileManager.default.createDirectory(at: albumPreviewDir, withIntermediateDirectories: true)
            do {
                _ = try await runner.runStream(
                    args: ["album-fetch", item.id, dest.path],
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if evt.event == "progress" {
                            self.albumPreviewProgress = min(max((evt.pct ?? 0) / 100.0, 0), 1)
                            let spd = evt.speedMibs ?? 0
                            self.albumPreviewStatusText = String(format: "正在传输 %.0f%%（%.1f MiB/s）", evt.pct ?? 0, spd)
                        }
                    }
                }
                if albumPreviewItem?.id == item.id {
                    albumPreviewLocalURL = dest
                    albumPreviewStatusText = ""
                }
                if item.isVideo {
                    generateVideoThumbIfNeeded(for: item, videoURL: dest)
                } else if albumThumbPaths[item.id] == nil {
                    albumThumbPaths[item.id] = dest.path
                }
            } catch {
                if albumPreviewItem?.id == item.id {
                    albumPreviewStatusText = ""
                    alertMessage = error.localizedDescription
                }
            }
        }
    }

    func closeAlbumPreview() {
        if isLoadingAlbumPreview {
            runner.cancelActive()
        }
        albumPreviewItem = nil
        albumPreviewLocalURL = nil
        albumPreviewProgress = 0
        albumPreviewStatusText = ""
    }

    func stepAlbumPreview(delta: Int) {
        guard let current = albumPreviewItem else { return }
        let list = filteredAlbumItems
        guard let idx = list.firstIndex(where: { $0.id == current.id }) else { return }
        let next = idx + delta
        guard next >= 0 && next < list.count else { return }
        openAlbumPreview(list[next])
    }

    private func generateVideoThumbIfNeeded(for item: AlbumItem, videoURL: URL) {
        let thumbDest = albumThumbsDir.appendingPathComponent("\(stableCacheKey(item.id)).jpg")
        if FileManager.default.fileExists(atPath: thumbDest.path) {
            albumThumbPaths[item.id] = thumbDest.path
            return
        }
        let itemId = item.id
        Task.detached(priority: .utility) {
            let asset = AVURLAsset(url: videoURL)
            let generator = AVAssetImageGenerator(asset: asset)
            generator.appliesPreferredTrackTransform = true
            generator.maximumSize = CGSize(width: 640, height: 360)
            guard let cgImg = try? await generator.image(at: .zero).image else { return }
            let rep = NSBitmapImageRep(cgImage: cgImg)
            guard let jpeg = rep.representation(using: .jpeg, properties: [.compressionFactor: 0.82]) else { return }
            try? FileManager.default.createDirectory(at: thumbDest.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? jpeg.write(to: thumbDest, options: .atomic)
            await MainActor.run { [weak self] in
                self?.albumThumbPaths[itemId] = thumbDest.path
            }
        }
    }

    func exportAlbumItems(_ items: [AlbumItem], organize: AlbumOrganizeMode? = nil) {
        guard !items.isEmpty else { return }
        guard let outDir = pickDirectory(prompt: "导出到此文件夹") else { return }
        let mode = organize ?? albumOrganizeMode
        let ids = items.map(\.id)

        Task {
            await stopAlbumThumbSync()
            isAlbumBusy = true
            albumProgress = 0
            albumStatusText = "准备导出 \(ids.count) 项…"
            defer {
                isAlbumBusy = false
                albumProgress = 0
                albumStatusText = ""
            }
            do {
                let last = try await runner.runStream(
                    args: ["album-export", "--out-dir", outDir.path, "--organize", mode.rawValue] + ids,
                    switchIP: switchIP,
                    ftpPort: ftpPort,
                    keysPath: keysPath
                ) { [weak weakSelf = self] evt in
                    Task { @MainActor in
                        guard let self = weakSelf else { return }
                        if evt.event == "progress" {
                            self.albumProgress = min(max((evt.pct ?? 0) / 100.0, 0), 1)
                            let spd = evt.speedMibs ?? 0
                            self.albumStatusText = String(
                                format: "导出 [%d/%d] %@ — %.1f%%（%.1f MiB/s）",
                                evt.index ?? 0,
                                evt.totalFiles ?? ids.count,
                                evt.file ?? "",
                                evt.pct ?? 0,
                                spd
                            )
                        }
                    }
                }
                let count = last?.downloaded ?? ids.count
                let total = formatBytes(last?.totalBytes ?? 0)
                showToast("已导出 \(count) 项（\(total)）")
                NSWorkspace.shared.open(outDir)
            } catch {
                alertMessage = error.localizedDescription
            }
        }
    }

    func clearAlbumCache() {
        try? FileManager.default.removeItem(at: albumCacheRoot)
        albumThumbPaths.removeAll()
        showToast("已清理本地相册缓存")
    }

    // MARK: - File Pickers
    func pickSaveURL(suggestedName: String) -> URL? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggestedName
        panel.canCreateDirectories = true
        return panel.runModal() == .OK ? panel.url : nil
    }
    func pickFiles(allowedExtensions: [String], allowsMultiple: Bool, allowDirectories: Bool = false) -> [URL] {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = allowDirectories
        panel.allowsMultipleSelection = allowsMultiple
        if !allowedExtensions.isEmpty {
            panel.allowedContentTypes = allowedExtensions.compactMap { .init(filenameExtension: $0) }
        }
        return panel.runModal() == .OK ? panel.urls : []
    }

    func pickDirectory(prompt: String = "选择") -> URL? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = prompt
        return panel.runModal() == .OK ? panel.url : nil
    }
}
