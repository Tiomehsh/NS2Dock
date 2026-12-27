import AppKit
import AVFoundation
import AVKit
import ImageIO
import SwiftUI

private final class AlbumThumbImageCache: @unchecked Sendable {
    static let shared = AlbumThumbImageCache()
    private let cache: NSCache<NSString, NSImage> = {
        let c = NSCache<NSString, NSImage>()
        c.countLimit = 400
        return c
    }()

    func image(for path: String) -> NSImage? {
        cache.object(forKey: path as NSString)
    }

    func store(_ img: NSImage, for path: String) {
        cache.setObject(img, forKey: path as NSString)
    }

    func clear() {
        cache.removeAllObjects()
    }
}

private func decodeThumbnail(at path: String, maxPixel: Int = 520) -> NSImage? {
    if let cached = AlbumThumbImageCache.shared.image(for: path) {
        return cached
    }
    let url = URL(fileURLWithPath: path)
    guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else {
        return nil
    }
    let opts: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: maxPixel,
        kCGImageSourceShouldCacheImmediately: true,
    ]
    guard let cg = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary) else {
        return nil
    }
    let img = NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
    AlbumThumbImageCache.shared.store(img, for: path)
    return img
}

struct AlbumView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme

    private let columns = [
        GridItem(.adaptive(minimum: 184, maximum: 240), spacing: 12)
    ]

    private var filtered: [AlbumItem] {
        state.filteredAlbumItems
    }

    private var selectedInFiltered: [AlbumItem] {
        filtered.filter { state.albumSelectedIds.contains($0.id) }
    }

    private var exportTargets: [AlbumItem] {
        selectedInFiltered.isEmpty ? filtered : selectedInFiltered
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header
            HStack(spacing: 10) {
                Text("相册")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)

                if !state.albumModeLabel.isEmpty {
                    KettuChip(label: state.albumModeLabel, tint: theme.ok)
                }

                Spacer()

                Button(state.isLoadingAlbum ? "读取中…" : "刷新") {
                    state.loadAlbum()
                }
                .buttonStyle(KettuButtonStyle(variant: .secondary))
                .disabled(state.isLoadingAlbum || state.isAlbumBusy)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 12)

            // Filter & Action Bar
            if !state.albumItems.isEmpty {
                HStack(spacing: 8) {
                    HStack(spacing: 4) {
                        ForEach(AlbumMediaFilter.allCases) { f in
                            StoreCategoryButton(
                                title: f.title,
                                isSelected: state.albumMediaFilter == f
                            ) {
                                state.albumMediaFilter = f
                            }
                        }
                    }

                    if !state.albumGames.isEmpty {
                        Menu {
                            Button("全部游戏") { state.albumGameFilter = "" }
                            Divider()
                            ForEach(state.albumGames, id: \.self) { g in
                                Button {
                                    state.albumGameFilter = g
                                } label: {
                                    if state.albumGameFilter == g {
                                        Label(g, systemImage: "checkmark")
                                    } else {
                                        Text(g)
                                    }
                                }
                            }
                        } label: {
                            HStack(spacing: 5) {
                                Text(state.albumGameFilter.isEmpty ? "全部游戏" : state.albumGameFilter)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .frame(maxWidth: 150, alignment: .leading)
                                Image(systemName: "chevron.down")
                                    .font(.system(size: 9.5))
                            }
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(theme.ink)
                            .padding(.horizontal, 9)
                            .frame(height: 26)
                            .background(theme.card, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(theme.lineStrong, lineWidth: 1))
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                    }

                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass")
                            .font(.system(size: 11.5))
                            .foregroundStyle(theme.faint)
                        TextField("搜索", text: $state.albumSearchText)
                            .textFieldStyle(.plain)
                            .font(.system(size: 12))
                            .foregroundStyle(theme.ink)
                        if !state.albumSearchText.isEmpty {
                            Button { state.albumSearchText = "" } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.system(size: 11))
                                    .foregroundStyle(theme.faint)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 8)
                    .frame(width: 150, height: 26)
                    .background(theme.card, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(theme.line, lineWidth: 1))

                    Spacer()

                    if !filtered.isEmpty {
                        if state.albumSelectedIds.isEmpty {
                            Button("全选") { state.selectAllFilteredAlbum() }
                                .buttonStyle(KettuButtonStyle(variant: .ghost, compact: true))
                        } else {
                            Button("取消 (\(selectedInFiltered.count))") { state.clearAlbumSelection() }
                                .buttonStyle(KettuButtonStyle(variant: .ghost, compact: true))
                        }

                        Menu {
                            ForEach(AlbumOrganizeMode.allCases) { m in
                                Button {
                                    state.albumOrganizeMode = m
                                } label: {
                                    if state.albumOrganizeMode == m {
                                        Label(m.title, systemImage: "checkmark")
                                    } else {
                                        Text(m.title)
                                    }
                                }
                            }
                        } label: {
                            HStack(spacing: 4) {
                                Text(state.albumOrganizeMode.title)
                                Image(systemName: "chevron.down")
                                    .font(.system(size: 9))
                            }
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(theme.muted)
                            .padding(.horizontal, 8)
                            .frame(height: 25)
                            .background(theme.subBtnBg, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(theme.line, lineWidth: 1))
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .disabled(state.isAlbumBusy)

                        Button {
                            state.exportAlbumItems(exportTargets)
                        } label: {
                            Text(selectedInFiltered.isEmpty ? "导出全部" : "导出 (\(selectedInFiltered.count))")
                        }
                        .buttonStyle(KettuButtonStyle(variant: .primary, compact: true))
                        .disabled(exportTargets.isEmpty || state.isAlbumBusy)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 12)
            }

            KettuHairline()

            // Active transfer bar
            if state.isAlbumBusy {
                HStack(spacing: 12) {
                    ProgressView(value: state.albumProgress).frame(width: 170)
                    Text(state.albumStatusText)
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.ink)
                        .lineLimit(1)
                    Spacer()
                    Button("取消") { state.cancelRunningTask() }
                        .buttonStyle(KettuButtonStyle(variant: .destructive, compact: true))
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 10)
                .background(theme.card)
                KettuHairline()
            }

            // Content
            if state.isLoadingAlbum && state.albumItems.isEmpty {
                VStack(spacing: 10) {
                    ProgressView()
                    Text("正在读取相册…")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.muted)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if state.albumErrorText != nil && state.albumItems.isEmpty {
                AlbumGuideView(errorText: state.albumErrorText, isEmptyAfterLoad: false)
            } else if state.albumItems.isEmpty {
                AlbumGuideView(errorText: nil, isEmptyAfterLoad: state.albumLoadedOnce)
            } else if filtered.isEmpty {
                VStack(spacing: 8) {
                    Text("无匹配内容")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.muted)
                    Button("清除筛选") {
                        state.albumMediaFilter = .all
                        state.albumGameFilter = ""
                        state.albumSearchText = ""
                    }
                    .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 12) {
                        ForEach(filtered) { item in
                            AlbumMediaCard(
                                item: item,
                                thumbPath: state.albumThumbPaths[item.id],
                                isSelected: state.albumSelectedIds.contains(item.id),
                                selectionMode: !state.albumSelectedIds.isEmpty,
                                onToggleSelect: { state.toggleAlbumSelection(item.id) },
                                onPreview: { state.openAlbumPreview(item) },
                                onExport: { state.exportAlbumItems([item]) }
                            )
                        }
                    }
                    .padding(.horizontal, 24)
                    .padding(.vertical, 16)
                }
            }

            KettuHairline()

            // Footer
            HStack(spacing: 8) {
                let totalSize = filtered.reduce(Int64(0)) { $0 + $1.size }
                Text("\(filtered.count) 项 · \(formatBytes(totalSize))")
                    .font(.system(size: 11.5))
                    .foregroundStyle(theme.faint)
                if state.isSyncingAlbumThumbs {
                    ProgressView()
                        .controlSize(.mini)
                }
                Spacer()
                if !state.albumThumbPaths.isEmpty {
                    Button("清缓存") {
                        AlbumThumbImageCache.shared.clear()
                        state.clearAlbumCache()
                    }
                    .buttonStyle(KettuButtonStyle(variant: .ghost, compact: true))
                }
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 7)
        }
        .sheet(item: $state.albumPreviewItem) { item in
            AlbumPreviewSheet(item: item)
                .environmentObject(state)
                .environment(\.kettu, theme)
        }
    }
}

private struct AlbumGuideView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let errorText: String?
    let isEmptyAfterLoad: Bool

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: isEmptyAfterLoad ? "photo.on.rectangle.angled" : "cable.connector")
                .font(.system(size: 30, weight: .light))
                .foregroundStyle(theme.muted)

            Text(isEmptyAfterLoad ? "相册为空" : "通过 USB 连接 Switch 2 查看相册")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(theme.ink)

            if let errorText, !errorText.isEmpty {
                Text(errorText)
                    .font(.system(size: 12))
                    .foregroundStyle(theme.warn)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 460)
            } else if isEmptyAfterLoad {
                Text("主机当前没有可读取的照片或视频。")
                    .font(.system(size: 12.5))
                    .foregroundStyle(theme.muted)
            } else {
                Text("用数据线连接主机底部 USB-C 口，在主机打开「设置 → 数据管理 → 管理画面照片和视频 → 以 USB 连接方式复制到电脑」。")
                    .font(.system(size: 12.5))
                    .foregroundStyle(theme.muted)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 460)
            }

            Button(state.isLoadingAlbum ? "读取中…" : "连接并读取") {
                state.loadAlbum()
            }
            .buttonStyle(KettuButtonStyle(variant: .primary))
            .disabled(state.isLoadingAlbum)
            .padding(.top, 4)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct AlbumMediaCard: View {
    @Environment(\.kettu) private var theme
    let item: AlbumItem
    let thumbPath: String?
    let isSelected: Bool
    let selectionMode: Bool
    let onToggleSelect: () -> Void
    let onPreview: () -> Void
    let onExport: () -> Void

    @State private var isHovered = false
    @State private var thumbImage: NSImage?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack {
                Color.black.opacity(theme.isDark ? 0.35 : 0.08)

                if let thumbImage {
                    Image(nsImage: thumbImage)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                        .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
                        .clipped()
                } else {
                    Image(systemName: item.isVideo ? "video.fill" : "photo")
                        .font(.system(size: 24, weight: .light))
                        .foregroundStyle(theme.faint)
                }

                if item.isVideo && thumbImage != nil {
                    Image(systemName: "play.circle.fill")
                        .font(.system(size: 28))
                        .foregroundStyle(.white.opacity(0.9))
                        .shadow(color: .black.opacity(0.45), radius: 6, y: 2)
                }

                VStack {
                    HStack {
                        Button(action: onToggleSelect) {
                            ZStack {
                                Circle()
                                    .fill(isSelected ? theme.info : Color.black.opacity(0.42))
                                    .frame(width: 20, height: 20)
                                Circle()
                                    .strokeBorder(.white.opacity(0.85), lineWidth: 1.5)
                                    .frame(width: 20, height: 20)
                                if isSelected {
                                    Image(systemName: "checkmark")
                                        .font(.system(size: 10, weight: .bold))
                                        .foregroundStyle(.white)
                                }
                            }
                        }
                        .buttonStyle(.plain)
                        .opacity(isSelected || isHovered || selectionMode ? 1 : 0)
                        Spacer()
                    }
                    Spacer()
                    if item.isVideo {
                        HStack {
                            Spacer()
                            Image(systemName: "video.fill")
                                .font(.system(size: 9.5))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 3)
                                .background(Color.black.opacity(0.55), in: RoundedRectangle(cornerRadius: 4, style: .continuous))
                        }
                    }
                }
                .padding(7)
            }
            .aspectRatio(16.0 / 9.0, contentMode: .fit)
            .clipped()

            HStack(spacing: 6) {
                Text(item.displaySubtitle)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(theme.ink)
                    .lineLimit(1)
                    .truncationMode(.tail)
                Spacer(minLength: 4)
                Text(formatBytes(item.size))
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(theme.faint)
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 7)
        }
        .background(isHovered ? theme.cardHover : theme.card, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(isSelected ? theme.info : (isHovered ? theme.lineStrong : theme.line), lineWidth: isSelected ? 2 : 1)
        )
        .contentShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .onHover { isHovered = $0 }
        .onTapGesture {
            if NSEvent.modifierFlags.contains(.command) || selectionMode {
                onToggleSelect()
            } else {
                onPreview()
            }
        }
        .contextMenu {
            Button(item.isVideo ? "播放" : "查看") { onPreview() }
            Button(isSelected ? "取消选中" : "选中") { onToggleSelect() }
            Button("导出…") { onExport() }
        }
        .task(id: thumbPath) {
            guard let thumbPath else {
                thumbImage = nil
                return
            }
            if let cached = AlbumThumbImageCache.shared.image(for: thumbPath) {
                thumbImage = cached
                return
            }
            let decoded = await Task.detached(priority: .utility) {
                decodeThumbnail(at: thumbPath)
            }.value
            thumbImage = decoded
        }
    }
}

private struct AlbumPreviewSheet: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let item: AlbumItem

    @State private var player: AVPlayer?
    @State private var photoImage: NSImage?
    @State private var zoomScale: CGFloat = 1.0

    private var currentIndex: Int? {
        state.filteredAlbumItems.firstIndex(where: { $0.id == item.id })
    }

    private var hasPrev: Bool {
        guard let i = currentIndex else { return false }
        return i > 0
    }

    private var hasNext: Bool {
        guard let i = currentIndex else { return false }
        return i + 1 < state.filteredAlbumItems.count
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.gameName.isEmpty ? item.name : item.gameName)
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(theme.ink)
                        .lineLimit(1)
                    HStack(spacing: 8) {
                        if !item.capturedAt.isEmpty { Text(item.capturedAt) }
                        if let res = item.resolutionText { Text(res) }
                        Text(formatBytes(item.size))
                    }
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(theme.muted)
                }

                Spacer()

                HStack(spacing: 4) {
                    KettuIconButton(
                        systemName: "chevron.left",
                        helpText: "上一项",
                        disabled: !hasPrev
                    ) {
                        state.stepAlbumPreview(delta: -1)
                    }
                    KettuIconButton(
                        systemName: "chevron.right",
                        helpText: "下一项",
                        disabled: !hasNext
                    ) {
                        state.stepAlbumPreview(delta: 1)
                    }
                }

                if !item.isVideo, let photoImage {
                    Button("复制") {
                        let pb = NSPasteboard.general
                        pb.clearContents()
                        pb.writeObjects([photoImage])
                        state.showToast("已复制到剪贴板")
                    }
                    .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                }

                if let url = state.albumPreviewLocalURL {
                    Button("访达") {
                        NSWorkspace.shared.activateFileViewerSelecting([url])
                    }
                    .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                }

                Button("导出") {
                    state.exportAlbumItems([item])
                }
                .buttonStyle(KettuButtonStyle(variant: .primary, compact: true))
                .disabled(state.isAlbumBusy)

                KettuIconButton(systemName: "xmark", helpText: "关闭") {
                    player?.pause()
                    player = nil
                    state.closeAlbumPreview()
                }
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 11)
            .background(theme.surface)

            KettuHairline()

            ZStack {
                Color.black.opacity(theme.isDark ? 0.85 : 0.92)

                if state.isLoadingAlbumPreview {
                    VStack(spacing: 10) {
                        ProgressView(value: state.albumPreviewProgress)
                            .frame(width: 220)
                        Text(state.albumPreviewStatusText.isEmpty ? "正在读取…" : state.albumPreviewStatusText)
                            .font(.system(size: 12))
                            .foregroundStyle(.white.opacity(0.85))
                    }
                } else if item.isVideo {
                    if let player {
                        VideoPlayer(player: player)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        Text("无法播放此视频")
                            .font(.system(size: 13))
                            .foregroundStyle(.white.opacity(0.7))
                    }
                } else if let photoImage {
                    GeometryReader { geo in
                        if zoomScale <= 1.01 {
                            Image(nsImage: photoImage)
                                .resizable()
                                .aspectRatio(contentMode: .fit)
                                .frame(width: geo.size.width, height: geo.size.height)
                        } else {
                            ScrollView([.horizontal, .vertical]) {
                                Image(nsImage: photoImage)
                                    .resizable()
                                    .aspectRatio(contentMode: .fit)
                                    .frame(
                                        width: geo.size.width * zoomScale,
                                        height: geo.size.height * zoomScale
                                    )
                            }
                        }
                    }
                    .padding(12)
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        withAnimation(.easeInOut(duration: 0.16)) {
                            zoomScale = zoomScale > 1.01 ? 1.0 : 2.0
                        }
                    }
                } else {
                    Text("加载失败")
                        .font(.system(size: 13))
                        .foregroundStyle(.white.opacity(0.7))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(width: 900, height: 600)
        .onChange(of: state.albumPreviewLocalURL) { _, newURL in
            loadMedia(from: newURL)
        }
        .onAppear {
            loadMedia(from: state.albumPreviewLocalURL)
        }
        .onDisappear {
            player?.pause()
            player = nil
        }
    }

    private func loadMedia(from url: URL?) {
        player?.pause()
        player = nil
        photoImage = nil
        zoomScale = 1.0
        guard let url else { return }
        if item.isVideo {
            let p = AVPlayer(url: url)
            player = p
            p.play()
        } else {
            photoImage = NSImage(contentsOf: url)
        }
    }
}
