import AppKit
import SwiftUI
import UniformTypeIdentifiers

// MARK: - Kettu Theme Tokens

struct KettuPalette {
    let isDark: Bool

    var desk: Color { isDark ? Color(red: 0.055, green: 0.055, blue: 0.063) : Color(red: 0.957, green: 0.957, blue: 0.965) }
    var sheet: Color { isDark ? Color(red: 0.078, green: 0.078, blue: 0.086) : .white }
    var card: Color { isDark ? Color(red: 0.110, green: 0.110, blue: 0.122) : Color(red: 0.980, green: 0.980, blue: 0.984) }
    var cardHover: Color { isDark ? Color(red: 0.133, green: 0.133, blue: 0.149) : Color(red: 0.957, green: 0.957, blue: 0.965) }
    var surface: Color { isDark ? Color(red: 0.129, green: 0.129, blue: 0.141) : .white }
    var subtle: Color { isDark ? Color(red: 0.165, green: 0.165, blue: 0.176) : Color(red: 0.945, green: 0.945, blue: 0.957) }

    var line: Color { isDark ? Color.white.opacity(0.08) : Color.black.opacity(0.07) }
    var lineStrong: Color { isDark ? Color.white.opacity(0.14) : Color.black.opacity(0.13) }

    var ink: Color { isDark ? Color(red: 0.957, green: 0.957, blue: 0.961) : Color(red: 0.078, green: 0.078, blue: 0.086) }
    var muted: Color { isDark ? Color.white.opacity(0.62) : Color.black.opacity(0.60) }
    var faint: Color { isDark ? Color.white.opacity(0.40) : Color.black.opacity(0.42) }

    var hover: Color { isDark ? Color.white.opacity(0.06) : Color.black.opacity(0.04) }
    var active: Color { isDark ? Color.white.opacity(0.09) : Color.black.opacity(0.07) }

    var primaryBg: Color { isDark ? Color(red: 0.957, green: 0.957, blue: 0.961) : Color(red: 0.078, green: 0.078, blue: 0.086) }
    var primaryFg: Color { isDark ? Color(red: 0.067, green: 0.067, blue: 0.075) : .white }
    var subBtnBg: Color { isDark ? Color.white.opacity(0.05) : Color.black.opacity(0.04) }
    var subBtnHover: Color { isDark ? Color.white.opacity(0.10) : Color.black.opacity(0.08) }

    var ok: Color { Color(red: 0.247, green: 0.749, blue: 0.525) }
    var info: Color { Color(red: 0.420, green: 0.608, blue: 1.000) }
    var warn: Color { Color(red: 0.961, green: 0.620, blue: 0.043) }
    var fox: Color { Color(red: 1.000, green: 0.420, blue: 0.173) }
    var danger: Color { Color(red: 0.941, green: 0.431, blue: 0.404) }
}

private struct KettuPaletteKey: EnvironmentKey {
    static let defaultValue = KettuPalette(isDark: true)
}

extension EnvironmentValues {
    var kettu: KettuPalette {
        get { self[KettuPaletteKey.self] }
        set { self[KettuPaletteKey.self] = newValue }
    }
}

// MARK: - Shared Kettu Controls

enum KettuButtonVariant {
    case primary
    case secondary
    case ghost
    case warning
    case destructive
}

struct KettuButtonStyle: ButtonStyle {
    @Environment(\.kettu) private var theme
    @Environment(\.isEnabled) private var isEnabled
    let variant: KettuButtonVariant
    var compact: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        KettuButtonBody(
            configuration: configuration,
            variant: variant,
            compact: compact,
            theme: theme,
            isEnabled: isEnabled
        )
    }

    private struct KettuButtonBody: View {
        let configuration: ButtonStyle.Configuration
        let variant: KettuButtonVariant
        let compact: Bool
        let theme: KettuPalette
        let isEnabled: Bool
        @State private var isHovered = false

        var body: some View {
            configuration.label
                .font(.system(size: compact ? 12 : 12.5, weight: .medium))
                .foregroundStyle(foreground)
                .padding(.horizontal, compact ? 9 : 11)
                .frame(height: compact ? 25 : 28)
                .background(background, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .strokeBorder(borderColor, lineWidth: 1)
                )
                .opacity(!isEnabled && variant != .primary ? 0.40 : (configuration.isPressed ? 0.82 : 1.0))
                .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                .onHover { isHovered = $0 }
        }

        private var foreground: Color {
            if !isEnabled && variant == .primary { return theme.faint }
            switch variant {
            case .primary: return theme.primaryFg
            case .secondary: return theme.ink
            case .ghost: return isHovered ? theme.ink : theme.muted
            case .warning: return theme.warn
            case .destructive: return theme.danger
            }
        }

        private var background: Color {
            if !isEnabled && variant == .primary { return theme.subtle }
            switch variant {
            case .primary: return theme.primaryBg.opacity(isHovered ? 0.90 : 1.0)
            case .secondary: return isHovered ? theme.subBtnHover : theme.subBtnBg
            case .ghost: return isHovered ? theme.hover : .clear
            case .warning: return theme.warn.opacity(isHovered ? 0.20 : 0.14)
            case .destructive: return theme.danger.opacity(isHovered ? 0.20 : 0.12)
            }
        }

        private var borderColor: Color {
            if !isEnabled && variant == .primary { return theme.line }
            switch variant {
            case .primary, .ghost: return .clear
            case .secondary: return theme.lineStrong
            case .warning: return theme.warn.opacity(0.40)
            case .destructive: return theme.danger.opacity(0.35)
            }
        }
    }
}

struct KettuIconButton: View {
    @Environment(\.kettu) private var theme
    let systemName: String
    let helpText: String
    var disabled: Bool = false
    let action: () -> Void
    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: systemName)
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(isHovered && !disabled ? theme.ink : theme.muted)
                .frame(width: 26, height: 26)
                .background(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(isHovered && !disabled ? theme.hover : .clear)
                )
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.4 : 1)
        .help(helpText)
        .accessibilityLabel(helpText)
        .onHover { isHovered = $0 }
    }
}

struct KettuChip: View {
    @Environment(\.kettu) private var theme
    let label: String
    var tint: Color? = nil

    var body: some View {
        Text(label)
            .font(.system(size: 11, weight: .medium))
            .foregroundStyle(tint ?? theme.muted)
            .padding(.horizontal, 7)
            .padding(.vertical, 2.5)
            .background(
                (tint != nil ? tint!.opacity(0.14) : theme.active),
                in: RoundedRectangle(cornerRadius: 5, style: .continuous)
            )
            .fixedSize()
    }
}

struct KettuTextField: View {
    @Environment(\.kettu) private var theme
    let placeholder: String
    @Binding var text: String
    var monospaced: Bool = false
    var useCardBg: Bool = false

    var body: some View {
        TextField(placeholder, text: $text)
            .textFieldStyle(.plain)
            .font(monospaced ? .system(size: 12.5, design: .monospaced) : .system(size: 12.5))
            .foregroundStyle(theme.ink)
            .padding(.horizontal, 10)
            .frame(height: 29)
            .background(useCardBg ? theme.card : theme.sheet, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(theme.line, lineWidth: 1)
            )
    }
}

struct KettuPanel<Content: View>: View {
    @Environment(\.kettu) private var theme
    var title: String? = nil
    var padding: CGFloat = 15
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let title {
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(theme.ink)
            }
            content()
        }
        .padding(padding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.card, in: RoundedRectangle(cornerRadius: 11, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 11, style: .continuous)
                .strokeBorder(theme.line, lineWidth: 1)
        )
    }
}

struct KettuSegmented<Option: Hashable & Identifiable>: View {
    @Environment(\.kettu) private var theme
    let options: [Option]
    let title: (Option) -> String
    @Binding var selection: Option

    var body: some View {
        HStack(spacing: 2) {
            ForEach(options) { opt in
                let isSelected = selection == opt
                Button {
                    selection = opt
                } label: {
                    Text(title(opt))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(isSelected ? theme.ink : theme.muted)
                        .padding(.horizontal, 12)
                        .frame(height: 24)
                        .background(
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(isSelected ? theme.subtle : .clear)
                                .shadow(color: isSelected ? .black.opacity(theme.isDark ? 0.25 : 0.08) : .clear, radius: 2, y: 1)
                        )
                        .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                }
                .buttonStyle(.plain)
                .fixedSize()
            }
        }
        .padding(2)
        .background(theme.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(theme.line, lineWidth: 1)
        )
    }
}

struct KettuHairline: View {
    @Environment(\.kettu) private var theme
    var body: some View {
        Rectangle()
            .fill(theme.line)
            .frame(height: 1)
    }
}

// MARK: - Root Shell

struct ContentView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.colorScheme) private var colorScheme
    @State private var showSettings = false

    private var theme: KettuPalette {
        KettuPalette(isDark: colorScheme == .dark)
    }

    var body: some View {
        HStack(spacing: 0) {
            SidebarView(showSettings: $showSettings)
                .frame(width: 196)

            ZStack(alignment: .bottom) {
                Group {
                    switch state.selectedTab {
                    case .install:
                        InstallView()
                    case .split:
                        SplitterView()
                    case .gamesMod:
                        GamesModView()
                    case .store:
                        StoreView()
                    case .album:
                        AlbumView()
                    case .files:
                        FileManagerView()
                    case .backup:
                        BackupView()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)

                if let toast = state.toastMessage {
                    HStack(spacing: 8) {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(theme.ok)
                        Text(toast)
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(theme.ink)
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .background(theme.surface, in: Capsule())
                    .overlay(Capsule().strokeBorder(theme.lineStrong, lineWidth: 1))
                    .shadow(color: .black.opacity(theme.isDark ? 0.45 : 0.14), radius: 12, y: 4)
                    .padding(.bottom, 18)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .background(theme.sheet)
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(theme.line, lineWidth: 1)
            )
            .shadow(color: .black.opacity(theme.isDark ? 0.35 : 0.06), radius: theme.isDark ? 2 : 4, y: 1)
            .padding(.top, 8)
            .padding(.trailing, 8)
            .padding(.bottom, 8)
            .animation(.easeInOut(duration: 0.18), value: state.toastMessage)
        }
        .background(theme.desk)
        .ignoresSafeArea(.container, edges: .top)
        .environment(\.kettu, theme)
        .sheet(isPresented: $showSettings) {
            SettingsSheet(isPresented: $showSettings)
                .environmentObject(state)
                .environment(\.kettu, theme)
        }
        .alert("提示", isPresented: Binding(
            get: { state.alertMessage != nil },
            set: { if !$0 { state.alertMessage = nil } }
        )) {
            Button("好", role: .cancel) { state.alertMessage = nil }
        } message: {
            Text(state.alertMessage ?? "")
        }
        .onAppear {
            state.bootstrap()
        }
        .onChange(of: state.selectedTab) { _, newTab in
            state.onTabChanged(to: newTab)
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            state.onAppBecameActive()
        }
    }
}

struct SidebarView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @Binding var showSettings: Bool
    @State private var hoveredTab: SidebarTab?

    var updateBadgeCount: Int {
        state.installedStorePackages.filter { $0.state == "update_available" }.count
    }

    var body: some View {
        VStack(spacing: 0) {
            // Room for macOS traffic lights
            Spacer().frame(height: 44)

            VStack(spacing: 2) {
                ForEach(SidebarTab.allCases) { tab in
                    let isSelected = state.selectedTab == tab
                    let isHovered = hoveredTab == tab
                    Button {
                        state.selectedTab = tab
                    } label: {
                        HStack(spacing: 9) {
                            Image(systemName: tab.icon)
                                .font(.system(size: 13.5, weight: .medium))
                                .frame(width: 17)
                                .foregroundStyle(isSelected ? theme.ink : theme.muted)
                            Text(tab.rawValue)
                                .font(.system(size: 13, weight: isSelected ? .medium : .regular))
                                .foregroundStyle(isSelected ? theme.ink : (isHovered ? theme.ink : theme.muted))
                            Spacer(minLength: 4)
                            if tab == .store && updateBadgeCount > 0 {
                                Text("\(updateBadgeCount)")
                                    .font(.system(size: 10.5, weight: .semibold).monospacedDigit())
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, 5.5)
                                    .frame(minWidth: 17, minHeight: 17)
                                    .background(theme.fox, in: Capsule())
                            }
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 32)
                        .background(
                            RoundedRectangle(cornerRadius: 7, style: .continuous)
                                .fill(isSelected ? theme.active : (isHovered ? theme.hover : .clear))
                        )
                        .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .onHover { hoveredTab = $0 ? tab : (hoveredTab == tab ? nil : hoveredTab) }
                }
            }
            .padding(.horizontal, 8)

            Spacer()

            if state.deviceStatus?.keysFound == false {
                Button {
                    showSettings = true
                } label: {
                    HStack(spacing: 7) {
                        Image(systemName: "key.slash")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.warn)
                        Text("未找到 prod.keys")
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(theme.warn)
                        Spacer()
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .background(theme.warn.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(theme.warn.opacity(0.28), lineWidth: 1))
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 10)
                .padding(.bottom, 10)
            }

            KettuHairline()
                .padding(.horizontal, 10)

            HStack(spacing: 8) {
                HStack(spacing: 10) {
                    SidebarConnDot(label: "USB", active: state.usbMtpReadyLive || state.usbAlbumReadyLive, activeColor: theme.ok)
                    SidebarConnDot(label: "FTP", active: state.ftpReadyLive, activeColor: theme.info)
                }
                Spacer(minLength: 4)
                HStack(spacing: 2) {
                    KettuIconButton(
                        systemName: "arrow.clockwise",
                        helpText: "刷新连接状态",
                        disabled: state.isCheckingDevice
                    ) {
                        Task { await state.refreshDeviceStatus() }
                    }
                    KettuIconButton(
                        systemName: "gearshape",
                        helpText: "设置"
                    ) {
                        showSettings = true
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
        }
    }
}

struct SidebarConnDot: View {
    @Environment(\.kettu) private var theme
    let label: String
    let active: Bool
    let activeColor: Color

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(active ? activeColor : theme.faint)
                .frame(width: 6, height: 6)
            Text(label)
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(active ? theme.ink : theme.muted)
        }
    }
}

struct SettingsSheet: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @Binding var isPresented: Bool
    @State private var portText = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("设置")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(theme.ink)

            VStack(spacing: 10) {
                HStack(spacing: 10) {
                    Text("主机 IP")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.muted)
                        .frame(width: 68, alignment: .leading)
                    KettuTextField(placeholder: "输入主机 IP", text: $state.switchIP, monospaced: true)
                }

                HStack(spacing: 10) {
                    Text("FTP 端口")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.muted)
                        .frame(width: 68, alignment: .leading)
                    KettuTextField(placeholder: "5000", text: $portText, monospaced: true)
                        .onAppear { portText = String(state.ftpPort) }
                        .onChange(of: portText) { _, newVal in
                            if let p = Int(newVal), p > 0 && p < 65536 {
                                state.ftpPort = p
                            }
                        }
                }

                HStack(spacing: 10) {
                    Text("密钥文件")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.muted)
                        .frame(width: 68, alignment: .leading)
                    Text(state.keysPath.isEmpty ? (state.deviceStatus?.keysFound == true ? "已自动识别" : "未设置") : URL(fileURLWithPath: state.keysPath).lastPathComponent)
                        .font(.system(size: 12))
                        .foregroundStyle(theme.muted)
                        .lineLimit(1)
                    Spacer()
                    Button("选择…") {
                        if let u = state.pickFiles(allowedExtensions: ["keys"], allowsMultiple: false).first {
                            state.keysPath = u.path
                            Task { await state.refreshDeviceStatus() }
                        }
                    }
                    .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                }
            }

            KettuHairline()

            HStack {
                Button("关闭") { isPresented = false }
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Spacer()
                Button("重新检测") {
                    Task {
                        await state.refreshDeviceStatus()
                        isPresented = false
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
            }
        }
        .padding(20)
        .frame(width: 360)
        .background(theme.surface)
    }
}

// MARK: - Tab 1: Install

struct InstallView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @State private var isDropTargeted = false

    var totalBytes: Int64 {
        state.romQueue.reduce(0) { $0 + $1.size }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("安装游戏")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)
                Spacer()
                if !state.romQueue.isEmpty {
                    Button("清空") { state.clearQueue() }
                        .buttonStyle(KettuButtonStyle(variant: .ghost))
                        .disabled(state.isPushing || state.isNormalizing)
                }
                Button {
                    let urls = state.pickFiles(
                        allowedExtensions: ["nsp", "xci", "nup", "nsz", "xcz"],
                        allowsMultiple: true,
                        allowDirectories: true
                    )
                    state.addPathsToQueue(urls)
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "plus")
                        Text("添加文件")
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
                .disabled(state.isPushing || state.isNormalizing)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 14)

            if state.romQueue.isEmpty {
                VStack {
                    Spacer()
                    VStack(spacing: 10) {
                        Image(systemName: "arrow.down.doc")
                            .font(.system(size: 32, weight: .light))
                            .foregroundStyle(isDropTargeted ? theme.ink : theme.muted)
                        Text("拖入 .nsp、.xci 或 .nup 文件")
                            .font(.system(size: 14, weight: .medium))
                            .foregroundStyle(theme.ink)
                        Text("支持多文件或文件夹，自动校验签名与规范命名")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.faint)
                        if state.isInspecting {
                            ProgressView().controlSize(.small).padding(.top, 4)
                        }
                    }
                    .frame(maxWidth: 520)
                    .frame(height: 250)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(isDropTargeted ? theme.cardHover : theme.card)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(
                                isDropTargeted ? theme.ink.opacity(0.45) : theme.lineStrong,
                                style: StrokeStyle(lineWidth: 1.5, dash: [6, 5])
                            )
                    )
                    .padding(.horizontal, 24)
                    Spacer()
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .onDrop(of: [.fileURL], isTargeted: $isDropTargeted, perform: handleDrop)
            } else {
                ScrollView {
                    LazyVStack(spacing: 8) {
                        if state.isInspecting {
                            ProgressView().controlSize(.small).padding(.vertical, 4)
                        }
                        ForEach(state.romQueue) { item in
                            RomCard(item: item)
                        }
                    }
                    .padding(.horizontal, 24)
                    .padding(.vertical, 8)
                }
                .onDrop(of: [.fileURL], isTargeted: $isDropTargeted, perform: handleDrop)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .stroke(theme.ink.opacity(0.4), lineWidth: isDropTargeted ? 2 : 0)
                        .padding(12)
                )
            }

            if state.isNormalizing {
                KettuHairline()
                HStack(spacing: 12) {
                    ProgressView(value: state.normalizeProgress).frame(width: 170)
                    Text(state.normalizeStatusText)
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
            }

            if state.isPushing || !state.pushStatusText.isEmpty {
                KettuHairline()
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(state.pushStatusText)
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(theme.ink)
                            .lineLimit(1)
                        Spacer()
                        if state.isPushing {
                            Button("取消") { state.cancelRunningTask() }
                                .buttonStyle(KettuButtonStyle(variant: .destructive, compact: true))
                        }
                    }
                    if state.isPushing {
                        ProgressView(value: state.pushProgress)
                    }
                    if !state.pushLogLines.isEmpty {
                        DisclosureGroup("传输日志") {
                            ScrollView {
                                VStack(alignment: .leading, spacing: 2) {
                                    ForEach(Array(state.pushLogLines.enumerated()), id: \.offset) { _, line in
                                        Text(line)
                                            .font(.system(size: 11, design: .monospaced))
                                            .foregroundStyle(theme.muted)
                                            .frame(maxWidth: .infinity, alignment: .leading)
                                    }
                                }
                            }
                            .frame(maxHeight: 80)
                        }
                        .font(.system(size: 12))
                        .foregroundStyle(theme.muted)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 10)
                .background(theme.card)
            }

            KettuHairline()

            VStack(spacing: 6) {
                if let reason = state.pushDisableReason, !state.romQueue.isEmpty && !state.isPushing {
                    HStack(spacing: 6) {
                        Image(systemName: reason.contains("无法") ? "xmark.octagon.fill" : "info.circle.fill")
                            .foregroundStyle(reason.contains("无法") ? theme.danger : theme.warn)
                        Text(reason)
                            .font(.system(size: 12))
                            .foregroundStyle(reason.contains("无法") ? theme.danger : theme.warn)
                        Spacer()
                    }
                    .padding(.horizontal, 24)
                    .padding(.top, 9)
                } else if state.pushHasFat32Warning && !state.isPushing {
                    HStack(spacing: 6) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(theme.warn)
                        Text("包含 ≥4 GiB 文件，FAT32 卡将无法写入")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.warn)
                        Spacer()
                    }
                    .padding(.horizontal, 24)
                    .padding(.top, 9)
                }

                HStack(spacing: 12) {
                    Picker("", selection: $state.pushTarget) {
                        ForEach(PushTarget.allCases) { target in
                            Text(target.title).tag(target)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.menu)
                    .frame(width: 230)
                    .disabled(state.isPushing || state.isNormalizing)

                    if state.hasBlockedItems {
                        Toggle("忽略风险继续", isOn: $state.forcePush)
                            .toggleStyle(.checkbox)
                            .font(.system(size: 12))
                            .foregroundStyle(theme.muted)
                            .disabled(state.isPushing || state.isNormalizing)
                    }

                    Spacer()

                    Text(state.romQueue.isEmpty ? "未选择文件" : "\(state.romQueue.count) 个文件 · \(formatBytes(totalBytes))")
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(theme.faint)

                    Button {
                        state.pushQueueToSwitch()
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: state.pushTarget == .ftpNsp ? "wifi" : "paperplane.fill")
                                .font(.system(size: 11.5))
                            Text(state.isPushing ? "传输中…" : state.pushTarget.actionTitle)
                        }
                    }
                    .buttonStyle(KettuButtonStyle(variant: .primary))
                    .disabled(state.pushDisableReason != nil)
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 12)
            }
            .background(theme.sheet)
        }
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        var collected: [URL] = []
        let group = DispatchGroup()
        let lock = NSLock()
        for p in providers {
            if p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                group.enter()
                p.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { data, _ in
                    defer { group.leave() }
                    if let d = data as? Data, let u = URL(dataRepresentation: d, relativeTo: nil) {
                        lock.lock(); collected.append(u); lock.unlock()
                    } else if let u = data as? URL {
                        lock.lock(); collected.append(u); lock.unlock()
                    }
                }
            }
        }
        group.notify(queue: .main) { state.addPathsToQueue(collected) }
        return true
    }
}

struct RomCard: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let item: RomInspectItem

    var badgeColor: Color {
        if item.rsaStatus == "restorable" { return theme.warn }
        switch item.status {
        case "ok": return theme.ok
        case "warn": return theme.warn
        default: return theme.danger
        }
    }

    var badgeText: String {
        if item.rsaStatus == "restorable" { return "可修复" }
        switch item.status {
        case "ok": return "可安装"
        case "warn": return "需注意"
        default: return "无法安装"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center, spacing: 10) {
                KettuChip(label: badgeText, tint: badgeColor)

                VStack(alignment: .leading, spacing: 2) {
                    Text(item.gameName)
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(theme.ink)
                        .lineLimit(1)
                    Text(item.filename)
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(theme.faint)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }

                Spacer(minLength: 8)

                Text(formatBytes(item.size))
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(theme.muted)

                if item.canNormalize == true {
                    Button("修复签名") { state.normalizeRomInQueue(item) }
                        .buttonStyle(KettuButtonStyle(variant: .warning, compact: true))
                        .disabled(state.isPushing || state.isNormalizing)
                }

                if item.needsRename && item.rsaStatus != "restorable" {
                    Button("重命名") { state.renameRomInPlace(item) }
                        .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                        .disabled(state.isPushing || state.isNormalizing)
                }

                if item.titles.count > 1 {
                    Button("拆包") {
                        state.splitSource = item
                        state.splitOutputs = []
                        state.selectedTab = .split
                    }
                    .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                    .disabled(state.isPushing || state.isNormalizing)
                }

                KettuIconButton(
                    systemName: "xmark",
                    helpText: "移出队列",
                    disabled: state.isPushing || state.isNormalizing
                ) {
                    state.removeFromQueue(item)
                }
            }

            HStack(spacing: 6) {
                KettuChip(label: item.kindLabel)
                KettuChip(label: item.format.uppercased())
                KettuChip(label: "v\(item.primaryVersion)\(item.displayVersion.flatMap { $0.isEmpty ? nil : " (\($0))" } ?? "")")
                if item.hasTicket == false && item.hasCartDist != true && item.format != "nup" {
                    KettuChip(label: "无票据", tint: theme.warn)
                }
                if item.rsaStatus == "restorable" {
                    KettuChip(label: "签名可修复", tint: theme.warn)
                } else if item.rsaStatus == "invalid" {
                    KettuChip(label: "签名失效", tint: theme.danger)
                }
            }

            if item.needsRename {
                Text("将命名为：\(item.recommendedName)")
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(theme.muted)
                    .textSelection(.enabled)
            }

            if !item.issues.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(item.issues, id: \.self) { msg in
                        Label(msg, systemImage: "xmark.octagon.fill")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.danger)
                    }
                }
                .padding(9)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(theme.danger.opacity(0.10), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }

            if !item.warnings.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(item.warnings, id: \.self) { msg in
                        Label(msg, systemImage: "exclamationmark.triangle.fill")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.warn)
                    }
                }
                .padding(9)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(theme.warn.opacity(0.10), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
        }
        .padding(13)
        .background(theme.card, in: RoundedRectangle(cornerRadius: 11, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 11, style: .continuous)
                .strokeBorder(item.status == "ok" ? theme.line : badgeColor.opacity(0.35), lineWidth: 1)
        )
    }
}

// MARK: - Tab 2: Split

struct SplitterView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @State private var isDropTargeted = false

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("拆包")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)
                Spacer()
                Button("选择文件") {
                    if let url = state.pickFiles(allowedExtensions: ["xci", "nsp"], allowsMultiple: false).first {
                        state.selectSplitSource(url)
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
                .disabled(state.isSplitting)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 14)

            if let src = state.splitSource {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        KettuPanel {
                            HStack {
                                Text(src.filename)
                                    .font(.system(size: 14, weight: .semibold))
                                    .foregroundStyle(theme.ink)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer()
                                Text(formatBytes(src.size))
                                    .font(.system(size: 12, design: .monospaced))
                                    .foregroundStyle(theme.muted)
                            }
                            ForEach(src.titles) { t in
                                HStack(spacing: 8) {
                                    KettuChip(
                                        label: t.typeLabel,
                                        tint: t.type == "Application" ? theme.info : (t.type == "Patch" ? theme.warn : .purple)
                                    )
                                    Text(t.titleId)
                                        .font(.system(size: 12, design: .monospaced))
                                        .foregroundStyle(theme.ink)
                                    Text("v\(t.version)")
                                        .font(.system(size: 12, design: .monospaced))
                                        .foregroundStyle(theme.muted)
                                }
                            }
                        }

                        KettuPanel {
                            HStack(spacing: 10) {
                                Text("输出目录")
                                    .font(.system(size: 12.5))
                                    .foregroundStyle(theme.muted)
                                    .frame(width: 64, alignment: .leading)
                                KettuTextField(placeholder: "", text: $state.splitOutDir)
                                Button("选择…") {
                                    if let u = state.pickDirectory(prompt: "选择") {
                                        state.splitOutDir = u.path
                                    }
                                }
                                .buttonStyle(KettuButtonStyle(variant: .secondary))
                            }
                            Toggle("尝试还原卡带签名", isOn: $state.restoreCartDist)
                                .toggleStyle(.checkbox)
                                .font(.system(size: 12.5))
                                .foregroundStyle(theme.muted)
                        }

                        if state.splitIsAlreadySingleClean {
                            HStack(spacing: 8) {
                                Image(systemName: "checkmark.circle.fill").foregroundStyle(theme.ok)
                                Text("该文件无需拆包")
                                    .font(.system(size: 12.5))
                                    .foregroundStyle(theme.ink)
                                Spacer()
                                Button("去安装") {
                                    state.addPathsToQueue([URL(fileURLWithPath: src.path)])
                                    state.selectedTab = .install
                                }
                                .buttonStyle(KettuButtonStyle(variant: .primary, compact: true))
                            }
                            .padding(12)
                            .background(theme.ok.opacity(0.10), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(theme.ok.opacity(0.28), lineWidth: 1))
                        }

                        HStack(spacing: 12) {
                            Button {
                                state.runSplit()
                            } label: {
                                HStack(spacing: 5) {
                                    Image(systemName: "scissors").font(.system(size: 12))
                                    Text(state.isSplitting ? "拆包中…" : "开始拆包")
                                }
                            }
                            .buttonStyle(KettuButtonStyle(variant: .primary))
                            .disabled(state.splitDisableReason != nil)

                            if let reason = state.splitDisableReason, !state.isSplitting {
                                Text(reason)
                                    .font(.system(size: 12))
                                    .foregroundStyle(theme.warn)
                            }
                            if state.isSplitting {
                                Button("取消") { state.cancelRunningTask() }
                                    .buttonStyle(KettuButtonStyle(variant: .destructive))
                            }
                            Spacer()
                        }

                        if state.isSplitting {
                            VStack(alignment: .leading, spacing: 6) {
                                Text(state.splitStatusText)
                                    .font(.system(size: 12.5))
                                    .foregroundStyle(theme.ink)
                                ProgressView(value: state.splitProgress)
                            }
                        }

                        if !state.splitOutputs.isEmpty {
                            KettuPanel(title: "已输出 \(state.splitOutputs.count) 个文件") {
                                ForEach(state.splitOutputs) { out in
                                    HStack(spacing: 8) {
                                        Circle()
                                            .fill(out.inspect.status == "ok" ? theme.ok : (out.inspect.status == "warn" ? theme.warn : theme.danger))
                                            .frame(width: 7, height: 7)
                                        Text(out.name)
                                            .font(.system(size: 12, design: .monospaced))
                                            .foregroundStyle(theme.ink)
                                        Spacer()
                                        Text(formatBytes(out.size))
                                            .font(.system(size: 12, design: .monospaced))
                                            .foregroundStyle(theme.muted)
                                    }
                                }
                                KettuHairline()
                                HStack {
                                    Button("打开目录") {
                                        NSWorkspace.shared.open(URL(fileURLWithPath: state.splitOutDir))
                                    }
                                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                                    Spacer()
                                    Button("送去安装") {
                                        state.sendSplitOutputsToQueue()
                                    }
                                    .buttonStyle(KettuButtonStyle(variant: .primary))
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 24)
                    .padding(.bottom, 24)
                }
                .onDrop(of: [.fileURL], isTargeted: $isDropTargeted, perform: handleSplitDrop)
            } else {
                VStack {
                    Spacer()
                    VStack(spacing: 10) {
                        Image(systemName: "square.split.2x2")
                            .font(.system(size: 32, weight: .light))
                            .foregroundStyle(isDropTargeted ? theme.ink : theme.muted)
                        Text("拖入或选择 .xci / .nsp 整合包")
                            .font(.system(size: 14, weight: .medium))
                            .foregroundStyle(theme.ink)
                        Text("拆分为独立的本体、升级补丁与 DLC 包")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.faint)
                    }
                    .frame(maxWidth: 520)
                    .frame(height: 250)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(isDropTargeted ? theme.cardHover : theme.card)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(
                                isDropTargeted ? theme.ink.opacity(0.45) : theme.lineStrong,
                                style: StrokeStyle(lineWidth: 1.5, dash: [6, 5])
                            )
                    )
                    .padding(.horizontal, 24)
                    Spacer()
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .onDrop(of: [.fileURL], isTargeted: $isDropTargeted, perform: handleSplitDrop)
            }
        }
    }

    private func handleSplitDrop(_ providers: [NSItemProvider]) -> Bool {
        guard let first = providers.first,
              first.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) else { return false }
        first.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { data, _ in
            let url: URL? = (data as? Data).flatMap { URL(dataRepresentation: $0, relativeTo: nil) } ?? (data as? URL)
            if let url { DispatchQueue.main.async { state.selectSplitSource(url) } }
        }
        return true
    }
}

// MARK: - Tab 3: Games & Mod

struct GamesModView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @State private var isModDropTargeted = false

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("游戏与 Mod")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)
                Spacer()
                Button(state.isLoadingOverview ? "读取中…" : "刷新") {
                    state.loadSwitchOverview()
                }
                .buttonStyle(KettuButtonStyle(variant: .secondary))
                .disabled(state.isLoadingOverview)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 14)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    KettuPanel(title: "上传 Mod") {
                        HStack(spacing: 10) {
                            Text("目标游戏")
                                .font(.system(size: 12.5))
                                .foregroundStyle(theme.muted)
                                .frame(width: 72, alignment: .leading)
                            KettuTextField(placeholder: "16 位游戏编号", text: $state.selectedModTid, monospaced: true)
                            if let homes = state.switchOverview?.homes, !homes.isEmpty {
                                Menu("选择已装游戏") {
                                    ForEach(homes) { g in
                                        Button("\(g.name ?? g.titleId)") {
                                            state.selectedModTid = g.titleId
                                        }
                                    }
                                }
                                .frame(width: 124)
                            }
                        }

                        HStack(spacing: 10) {
                            Text("Mod 文件夹")
                                .font(.system(size: 12.5))
                                .foregroundStyle(theme.muted)
                                .frame(width: 72, alignment: .leading)
                            KettuTextField(placeholder: "选择或拖入文件夹", text: $state.modLocalDir)
                            Button("浏览…") {
                                if let u = state.pickDirectory(prompt: "选择") {
                                    state.modLocalDir = u.path
                                }
                            }
                            .buttonStyle(KettuButtonStyle(variant: .secondary))
                        }

                        HStack {
                            if let reason = state.modUploadDisableReason,
                               !state.isUploadingMod,
                               (state.switchOverview != nil || state.ftpReadyLive) {
                                Text(reason)
                                    .font(.system(size: 12))
                                    .foregroundStyle(theme.warn)
                            }
                            Spacer()
                            Button(state.isUploadingMod ? "上传中…" : "上传") {
                                state.uploadMod()
                            }
                            .buttonStyle(KettuButtonStyle(variant: .primary))
                            .disabled(state.modUploadDisableReason != nil)
                        }
                        .padding(.top, 2)

                        if state.isUploadingMod {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(state.modStatusText)
                                    .font(.system(size: 12))
                                    .foregroundStyle(theme.muted)
                                ProgressView(value: state.modProgress)
                            }
                        }
                    }
                    .overlay(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .stroke(theme.ink.opacity(0.45), lineWidth: isModDropTargeted ? 2 : 0)
                    )
                    .onDrop(of: [.fileURL], isTargeted: $isModDropTargeted) { providers in
                        guard let first = providers.first,
                              first.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) else { return false }
                        first.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { data, _ in
                            let url: URL? = (data as? Data).flatMap { URL(dataRepresentation: $0, relativeTo: nil) } ?? (data as? URL)
                            if let url {
                                var isDir: ObjCBool = false
                                if FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), isDir.boolValue {
                                    DispatchQueue.main.async { state.modLocalDir = url.path }
                                }
                            }
                        }
                        return true
                    }

                    if let ov = state.switchOverview {
                        KettuPanel(title: "已装游戏（\(ov.homes.count)）") {
                            if ov.homes.isEmpty {
                                Text("暂无记录")
                                    .font(.system(size: 12.5))
                                    .foregroundStyle(theme.muted)
                                    .padding(.vertical, 6)
                            } else {
                                VStack(spacing: 0) {
                                    ForEach(ov.homes) { g in
                                        HStack(spacing: 12) {
                                            VStack(alignment: .leading, spacing: 3) {
                                                Text(g.name ?? g.titleId)
                                                    .font(.system(size: 13.5, weight: .medium))
                                                    .foregroundStyle(theme.ink)
                                                HStack(spacing: 6) {
                                                    Text(g.titleId)
                                                        .font(.system(size: 11.5, design: .monospaced))
                                                        .foregroundStyle(theme.faint)
                                                    if let dv = g.displayVersion, !dv.isEmpty {
                                                        KettuChip(label: "v\(dv)")
                                                    }
                                                    if g.dlcCount > 0 {
                                                        KettuChip(label: "DLC ×\(g.dlcCount)", tint: .purple)
                                                    }
                                                    if let st = g.storage {
                                                        KettuChip(label: st.uppercased())
                                                    }
                                                }
                                            }
                                            Spacer()
                                            Text(formatBytes(g.byteCount))
                                                .font(.system(size: 12, design: .monospaced))
                                                .foregroundStyle(theme.muted)
                                        }
                                        .padding(.vertical, 9)
                                        if g.id != ov.homes.last?.id {
                                            KettuHairline()
                                        }
                                    }
                                }
                            }
                        }

                        if !ov.nspLeftovers.isEmpty {
                            KettuPanel(title: "SD 待装目录（\(ov.nspLeftovers.count)）") {
                                VStack(spacing: 8) {
                                    ForEach(ov.nspLeftovers) { f in
                                        HStack {
                                            Text(f.name)
                                                .font(.system(size: 12, design: .monospaced))
                                                .foregroundStyle(theme.ink)
                                            Spacer()
                                            Text(formatBytes(f.size))
                                                .font(.system(size: 12, design: .monospaced))
                                                .foregroundStyle(theme.muted)
                                            Button("删除") {
                                                state.cleanNspLeftovers([f.name])
                                            }
                                            .buttonStyle(KettuButtonStyle(variant: .destructive, compact: true))
                                            .disabled(!state.ftpReadyLive || state.isLoadingOverview)
                                        }
                                    }
                                    KettuHairline()
                                    HStack {
                                        Spacer()
                                        Button("全部清空") {
                                            state.cleanNspLeftovers(ov.nspLeftovers.map { $0.name })
                                        }
                                        .buttonStyle(KettuButtonStyle(variant: .destructive))
                                        .disabled(!state.ftpReadyLive || state.isLoadingOverview)
                                    }
                                }
                            }
                        }
                    } else {
                        KettuPanel {
                            VStack(spacing: 10) {
                                Image(systemName: "wifi.exclamationmark")
                                    .font(.system(size: 28, weight: .light))
                                    .foregroundStyle(theme.muted)
                                Text("未连接到主机 FTP（端口 \(String(state.ftpPort))）")
                                    .font(.system(size: 14, weight: .medium))
                                    .foregroundStyle(theme.ink)
                                Button("连接") { state.loadSwitchOverview() }
                                    .buttonStyle(KettuButtonStyle(variant: .primary))
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 36)
                        }
                    }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 24)
            }
        }
    }
}

// MARK: - Tab 4: Store (Kettu Marketplace Style)

struct StoreView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @State private var detailPkgName: String?

    private var selectedDetailPkg: StorePackage? {
        guard let name = detailPkgName else { return nil }
        return state.storePackages.first { $0.name == name }
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header row: Title + Search + Refresh
            HStack(spacing: 12) {
                Text("软件商店")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)
                Spacer()
                if state.storeSubTab == .discover {
                    HStack(spacing: 7) {
                        Image(systemName: "magnifyingglass")
                            .font(.system(size: 12.5))
                            .foregroundStyle(theme.faint)
                        TextField("搜索软件", text: $state.storeSearchText)
                            .textFieldStyle(.plain)
                            .font(.system(size: 12.5))
                            .foregroundStyle(theme.ink)
                        if !state.storeSearchText.isEmpty {
                            Button { state.storeSearchText = "" } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.system(size: 12))
                                    .foregroundStyle(theme.faint)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 10)
                    .frame(width: 224, height: 30)
                    .background(theme.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .strokeBorder(theme.line, lineWidth: 1)
                    )
                }

                Button(state.isLoadingStore ? "同步中…" : "刷新") {
                    Task {
                        if state.storeSubTab == .installed {
                            await state.refreshDeviceStatus()
                            await state.loadStoreCatalog(forceRefresh: true, scanSD: true)
                        } else {
                            await state.loadStoreCatalog(forceRefresh: true, scanSD: state.ftpReadyLive)
                        }
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .secondary))
                .disabled(state.isLoadingStore || state.storeBusyPkg != nil)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 12)

            // Toolbar section: Segmented + Sort/Cache on row 1, Category bar on row 2
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 12) {
                    KettuSegmented(
                        options: StoreSubTab.allCases,
                        title: { $0.rawValue },
                        selection: $state.storeSubTab
                    )
                    Spacer()
                    if state.storeSubTab == .discover {
                        Picker("", selection: $state.storeSort) {
                            ForEach(StoreSortOrder.allCases) { ord in
                                Text(ord.rawValue).tag(ord)
                            }
                        }
                        .labelsHidden()
                        .pickerStyle(.menu)
                        .frame(width: 104)

                        if state.storeCacheFiles > 0 {
                            Button("清缓存") { state.clearStoreCache() }
                                .buttonStyle(KettuButtonStyle(variant: .ghost, compact: true))
                        }
                    }
                }

                if state.storeSubTab == .discover {
                    HStack(spacing: 4) {
                        ForEach(StoreCategoryFilter.allCases) { cat in
                            StoreCategoryButton(
                                title: cat.rawValue,
                                isSelected: state.storeCategory == cat
                            ) {
                                state.storeCategory = cat
                            }
                        }
                        Spacer(minLength: 0)
                    }
                }
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 12)

            KettuHairline()

            if state.storeBusyPkg != nil {
                HStack(spacing: 12) {
                    ProgressView(value: state.storeProgress).frame(width: 170)
                    Text(state.storeStepText)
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

            if state.storeSubTab == .discover {
                StoreDiscoverGridView(onSelectPkg: { detailPkgName = $0.name })
            } else {
                StoreInstalledGridView(onSelectPkg: { detailPkgName = $0.name })
            }
        }
        .sheet(isPresented: Binding(
            get: { selectedDetailPkg != nil },
            set: { if !$0 { detailPkgName = nil } }
        )) {
            if let pkg = selectedDetailPkg {
                StoreDetailSheet(pkg: pkg, onClose: { detailPkgName = nil })
                    .environmentObject(state)
                    .environment(\.kettu, theme)
            }
        }
        .sheet(item: $state.pendingStorePreview) { preview in
            StoreInstallPreviewSheet(preview: preview)
                .environmentObject(state)
                .environment(\.kettu, theme)
        }
        .onAppear {
            if state.storePackages.isEmpty && !state.isLoadingStore {
                Task { await state.loadStoreCatalog(forceRefresh: false, scanSD: state.ftpReadyLive) }
            }
        }
    }
}

struct StoreCategoryButton: View {
    @Environment(\.kettu) private var theme
    let title: String
    let isSelected: Bool
    let action: () -> Void
    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(isSelected ? theme.primaryFg : (isHovered ? theme.ink : theme.muted))
                .padding(.horizontal, 11)
                .frame(height: 26)
                .background(
                    Capsule().fill(isSelected ? theme.primaryBg : (isHovered ? theme.hover : .clear))
                )
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .fixedSize()
        .onHover { isHovered = $0 }
    }
}

struct StoreDiscoverGridView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let onSelectPkg: (StorePackage) -> Void

    private let columns = [
        GridItem(.adaptive(minimum: 320, maximum: 540), spacing: 10)
    ]

    var body: some View {
        if state.isLoadingStore && state.storePackages.isEmpty {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if state.filteredStorePackages.isEmpty {
            Text(state.storeCategory == .favorite ? "暂无收藏" : "无匹配结果")
                .font(.system(size: 13))
                .foregroundStyle(theme.muted)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 10) {
                    ForEach(state.filteredStorePackages) { pkg in
                        StoreGridCard(pkg: pkg, onOpenDetail: { onSelectPkg(pkg) })
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 16)
            }
        }
    }
}

struct StoreInstalledGridView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let onSelectPkg: (StorePackage) -> Void

    private let columns = [
        GridItem(.adaptive(minimum: 320, maximum: 540), spacing: 10)
    ]

    var body: some View {
        if state.isLoadingStore && !state.storeFtpScanned {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if !state.storeFtpScanned {
            VStack(spacing: 10) {
                Image(systemName: "wifi.exclamationmark")
                    .font(.system(size: 32, weight: .light))
                    .foregroundStyle(theme.muted)
                Text("未连接到主机 FTP（端口 \(String(state.ftpPort))）")
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(theme.ink)
                Button("连接并扫描") {
                    Task {
                        await state.refreshDeviceStatus()
                        await state.loadStoreCatalog(forceRefresh: false, scanSD: true)
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if state.installedStorePackages.isEmpty {
            VStack(spacing: 10) {
                Text("未扫描到已安装软件")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.muted)
                Button("浏览商店") { state.storeSubTab = .discover }
                    .buttonStyle(KettuButtonStyle(variant: .primary))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 10) {
                    ForEach(state.installedStorePackages) { pkg in
                        StoreGridCard(pkg: pkg, onOpenDetail: { onSelectPkg(pkg) })
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 16)
            }
        }
    }
}

struct StoreGridCard: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let pkg: StorePackage
    let onOpenDetail: () -> Void
    @State private var isHovered = false

    private var metaLine: String {
        var parts: [String] = []
        if !pkg.author.isEmpty { parts.append(pkg.author) }
        parts.append(pkg.categoryLabel)
        if !pkg.version.isEmpty { parts.append(pkg.version) }
        return parts.joined(separator: " · ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(alignment: .center, spacing: 10) {
                StoreIconView(iconURL: pkg.icon, category: pkg.category, size: 36)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        Text(pkg.title)
                            .font(.system(size: 13.5, weight: .semibold))
                            .foregroundStyle(theme.ink)
                            .lineLimit(1)
                            .truncationMode(.tail)
                        if pkg.isFavorite {
                            Image(systemName: "star.fill")
                                .font(.system(size: 9.5))
                                .foregroundStyle(theme.warn)
                        }
                    }
                    Text(metaLine)
                        .font(.system(size: 11.5))
                        .foregroundStyle(theme.faint)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                cardTrailingAction
            }

            Text(pkg.description.isEmpty ? " " : pkg.description)
                .font(.system(size: 12))
                .foregroundStyle(theme.muted)
                .lineLimit(2)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, minHeight: 34, alignment: .topLeading)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 13)
        .background(
            RoundedRectangle(cornerRadius: 11, style: .continuous)
                .fill(isHovered ? theme.cardHover : theme.card)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 11, style: .continuous)
                .strokeBorder(
                    pkg.state == "update_available" ? theme.warn.opacity(0.40) : (isHovered ? theme.lineStrong : theme.line),
                    lineWidth: 1
                )
        )
        .contentShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
        .onHover { isHovered = $0 }
        .onTapGesture { onOpenDetail() }
    }

    @ViewBuilder
    private var cardTrailingAction: some View {
        let action = pkg.cardAction
        switch action {
        case .download, .manualUpdate:
            Button(action == .manualUpdate ? "手动更新" : "下载") {
                if let url = URL(string: pkg.url), !pkg.url.isEmpty { NSWorkspace.shared.open(url) }
            }
            .buttonStyle(KettuButtonStyle(variant: action == .manualUpdate ? .warning : .secondary, compact: true))
            .disabled(pkg.url.isEmpty)
            .fixedSize()
        case .update:
            Button("更新") {
                state.previewStorePackage(pkg)
            }
            .buttonStyle(KettuButtonStyle(variant: .warning, compact: true))
            .disabled(state.storeBusyPkg != nil)
            .fixedSize()
        case .installed:
            HStack(spacing: 4) {
                if pkg.isPlugin == true && pkg.pluginRunning == true {
                    Circle().fill(theme.ok).frame(width: 6, height: 6)
                    Text("运行中")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(theme.ok)
                } else if pkg.isPlugin == true && pkg.pluginRunning == false {
                    Circle().fill(theme.warn).frame(width: 6, height: 6)
                    Text("待重启")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(theme.warn)
                } else {
                    Image(systemName: "checkmark")
                        .font(.system(size: 10.5, weight: .semibold))
                        .foregroundStyle(theme.ok)
                    Text("已装")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(theme.ok)
                }
            }
            .padding(.horizontal, 4)
            .fixedSize()
        case .install:
            Button("安装") {
                state.previewStorePackage(pkg)
            }
            .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
            .disabled(state.storeBusyPkg != nil)
            .fixedSize()
        }
    }
}

struct StoreDetailSheet: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let pkg: StorePackage
    let onClose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 12) {
                StoreIconView(iconURL: pkg.icon, category: pkg.category, size: 42)

                VStack(alignment: .leading, spacing: 2) {
                    Text(pkg.title)
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(theme.ink)
                    if !pkg.author.isEmpty {
                        Text(pkg.author)
                            .font(.system(size: 12))
                            .foregroundStyle(theme.muted)
                    }
                }
                Spacer()
                Button("关闭") { onClose() }
                    .buttonStyle(KettuButtonStyle(variant: .ghost, compact: true))
            }

            if !pkg.description.isEmpty {
                Text(pkg.description)
                    .font(.system(size: 13))
                    .foregroundStyle(theme.ink.opacity(0.85))
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: 6) {
                KettuChip(label: pkg.categoryLabel)
                if !pkg.version.isEmpty { KettuChip(label: pkg.version) }
                if pkg.size > 0 { KettuChip(label: formatBytes(pkg.size)) }
                if !pkg.published.isEmpty { KettuChip(label: pkg.published) }
                if pkg.installed {
                    KettuChip(
                        label: pkg.state == "update_available" ? "可更新" : "已是最新",
                        tint: pkg.state == "update_available" ? theme.warn : theme.ok
                    )
                    if pkg.isPlugin == true {
                        if pkg.pluginRunning == true {
                            KettuChip(label: "运行中", tint: theme.ok)
                        } else if pkg.pluginRunning == false {
                            KettuChip(label: "重启后生效", tint: theme.warn)
                        }
                    }
                }
            }

            if !pkg.target.isEmpty {
                Text("安装路径：\(pkg.target)")
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(theme.faint)
                    .textSelection(.enabled)
            }

            if !pkg.depends.isEmpty {
                HStack(spacing: 6) {
                    Text("依赖：")
                        .font(.system(size: 12))
                        .foregroundStyle(theme.warn)
                    ForEach(pkg.depends, id: \.self) { dep in
                        KettuChip(label: dep, tint: theme.warn)
                    }
                }
            }

            if !pkg.changelog.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("更新日志")
                        .font(.system(size: 12.5, weight: .semibold))
                        .foregroundStyle(theme.ink)
                    ScrollView {
                        Text(pkg.changelog)
                            .font(.system(size: 12))
                            .foregroundStyle(theme.muted)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .textSelection(.enabled)
                    }
                    .frame(maxHeight: 150)
                    .padding(10)
                    .background(theme.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(theme.line, lineWidth: 1))
                }
            }

            KettuHairline()

            HStack(spacing: 8) {
                Button {
                    state.toggleStoreFavorite(pkg)
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: pkg.isFavorite ? "star.fill" : "star")
                            .foregroundStyle(pkg.isFavorite ? theme.warn : theme.muted)
                        Text(pkg.isFavorite ? "已收藏" : "收藏")
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))

                if let url = URL(string: pkg.url), !pkg.url.isEmpty {
                    Button("项目主页") { NSWorkspace.shared.open(url) }
                        .buttonStyle(KettuButtonStyle(variant: .secondary, compact: true))
                }

                Spacer()

                if pkg.installed && pkg.name != "sphaira" && !pkg.isSystem && pkg.canInstall {
                    if pkg.isPlugin == true && !pkg.sdPath.lowercased().hasSuffix(".nro") {
                        Button("卸载") {
                            onClose()
                            state.uninstallStorePackage(pkg, nroOnly: false)
                        }
                        .buttonStyle(KettuButtonStyle(variant: .destructive, compact: true))
                        .disabled(!state.ftpReadyLive || state.storeBusyPkg != nil)
                    } else {
                        Menu("卸载") {
                            Button("卸载程序（保留配置）") {
                                onClose()
                                state.uninstallStorePackage(pkg, nroOnly: true)
                            }
                            Button("彻底卸载", role: .destructive) {
                                onClose()
                                state.uninstallStorePackage(pkg, nroOnly: false)
                            }
                        }
                        .controlSize(.small)
                        .frame(width: 64)
                        .disabled(!state.ftpReadyLive || state.storeBusyPkg != nil)
                    }
                }

                if pkg.isSystem || !pkg.canInstall {
                    Button("前往下载") {
                        if let url = URL(string: pkg.url) { NSWorkspace.shared.open(url) }
                    }
                    .buttonStyle(KettuButtonStyle(variant: .primary, compact: true))
                } else {
                    Button(pkg.installed ? (pkg.state == "update_available" ? "更新" : "重装") : "安装") {
                        onClose()
                        state.previewStorePackage(pkg)
                    }
                    .buttonStyle(KettuButtonStyle(variant: pkg.state == "update_available" ? .warning : .primary, compact: true))
                    .disabled(state.storeBusyPkg != nil)
                }
            }
        }
        .padding(20)
        .frame(width: 480)
        .background(theme.surface)
    }
}

struct StoreIconView: View {
    let iconURL: String
    let category: String
    let size: CGFloat

    var body: some View {
        Group {
            if let url = URL(string: iconURL), !iconURL.isEmpty {
                AsyncImage(url: url) { phase in
                    switch phase {
                    case .success(let image): image.resizable().scaledToFill()
                    default: StoreFallbackIcon(category: category)
                    }
                }
            } else {
                StoreFallbackIcon(category: category)
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

struct StoreFallbackIcon: View {
    let category: String

    var symbol: String {
        switch category {
        case "game": return "gamecontroller.fill"
        case "uti": return "wrench.and.screwdriver.fill"
        case "sys": return "cpu.fill"
        default: return "app.fill"
        }
    }

    var tint: Color {
        switch category {
        case "game": return .purple
        case "uti": return .orange
        case "sys": return .red
        default: return .blue
        }
    }

    var body: some View {
        ZStack {
            tint.opacity(0.16)
            Image(systemName: symbol)
                .font(.system(size: 15))
                .foregroundStyle(tint)
        }
    }
}

struct StoreInstallPreviewSheet: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let preview: StorePreviewResult

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Text("安装 \(preview.title)")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(theme.ink)
                KettuChip(label: preview.version)
                KettuChip(label: formatBytes(preview.totalBytes))
                Spacer()
            }

            HStack(spacing: 6) {
                if preview.addCount > 0 { KettuChip(label: "新增 \(preview.addCount)", tint: theme.ok) }
                if preview.replaceCount > 0 { KettuChip(label: "更新 \(preview.replaceCount)", tint: theme.info) }
                if preview.protectCount > 0 { KettuChip(label: "保留 \(preview.protectCount)", tint: theme.warn) }
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(preview.files) { f in
                        HStack(spacing: 8) {
                            KettuChip(
                                label: f.action == "add" ? "新增" : (f.action == "replace" ? "更新" : "保留"),
                                tint: f.action == "add" ? theme.ok : (f.action == "replace" ? theme.info : theme.warn)
                            )
                            Text(f.path)
                                .font(.system(size: 11.5, design: .monospaced))
                                .foregroundStyle(theme.ink)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer()
                            Text(formatBytes(f.size))
                                .font(.system(size: 11.5, design: .monospaced))
                                .foregroundStyle(theme.faint)
                        }
                    }
                }
                .padding(11)
            }
            .frame(maxHeight: 240)
            .background(theme.card, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(theme.line, lineWidth: 1))

            if preview.protectCount > 0 {
                Toggle("覆盖已有配置", isOn: $state.overwriteConfigsOnInstall)
                    .toggleStyle(.checkbox)
                    .font(.system(size: 12.5))
                    .foregroundStyle(theme.muted)
            }

            KettuHairline()

            HStack {
                if !state.ftpReadyLive {
                    Text("未连接到主机 FTP（端口 \(String(state.ftpPort))）")
                        .font(.system(size: 12))
                        .foregroundStyle(theme.warn)
                }
                Spacer()
                Button("取消") { state.pendingStorePreview = nil }
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Button("安装到主机") { state.confirmInstallPreview() }
                    .buttonStyle(KettuButtonStyle(variant: .primary))
                    .disabled(!state.ftpReadyLive)
            }
        }
        .padding(20)
        .frame(width: 540)
        .background(theme.surface)
    }
}

// MARK: - Tab 5: File Manager

struct FileManagerView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @State private var isDropTargeted = false
    @State private var showMkdirSheet = false
    @State private var renameTarget: FileEntry?
    @State private var deleteTarget: FileEntry?

    private var breadcrumbItems: [(title: String, path: String)] {
        var list: [(String, String)] = [("SD 卡", "/")]
        let parts = state.fsCurrentPath.split(separator: "/").map(String.init)
        var acc = ""
        for p in parts {
            acc += "/" + p
            list.append((p, acc))
        }
        return list
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header
            HStack(spacing: 10) {
                Text("文件管理")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)
                Spacer()
                Button("新建文件夹") { showMkdirSheet = true }
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                    .disabled(!state.ftpReadyLive || state.isLoadingFs || state.isFsTransferring)

                Button(state.isLoadingFs ? "读取中…" : "刷新") {
                    state.loadFsDirectory(state.fsCurrentPath)
                }
                .buttonStyle(KettuButtonStyle(variant: .secondary))
                .disabled(state.isLoadingFs || state.isFsTransferring)

                Button {
                    let urls = state.pickFiles(allowedExtensions: [], allowsMultiple: true, allowDirectories: true)
                    if !urls.isEmpty { state.fsUploadLocalURLs(urls) }
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "plus")
                        Text("上传")
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
                .disabled(!state.ftpReadyLive || state.isFsTransferring)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 12)

            // Toolbar: Up + Breadcrumbs + Filter + Quick Jumps
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    KettuIconButton(
                        systemName: "arrow.up",
                        helpText: "返回上级",
                        disabled: state.fsCurrentPath == "/" || !state.ftpReadyLive || state.isLoadingFs
                    ) {
                        state.fsGoUp()
                    }

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 4) {
                            ForEach(Array(breadcrumbItems.enumerated()), id: \.element.path) { idx, item in
                                if idx > 0 {
                                    Text("/")
                                        .font(.system(size: 11))
                                        .foregroundStyle(theme.faint)
                                }
                                let isLast = idx == breadcrumbItems.count - 1
                                Button {
                                    state.fsFilterText = ""
                                    state.loadFsDirectory(item.path)
                                } label: {
                                    Text(item.title)
                                        .font(.system(size: 12.5, weight: isLast ? .medium : .regular))
                                        .foregroundStyle(isLast ? theme.ink : theme.muted)
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 3)
                                        .background(
                                            RoundedRectangle(cornerRadius: 5, style: .continuous)
                                                .fill(.clear)
                                        )
                                }
                                .buttonStyle(.plain)
                                .disabled(!state.ftpReadyLive || state.isLoadingFs)
                            }
                        }
                        .padding(.horizontal, 8)
                    }
                    .frame(height: 30)
                    .background(theme.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(theme.line, lineWidth: 1))

                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass")
                            .font(.system(size: 12))
                            .foregroundStyle(theme.faint)
                        TextField("过滤当前目录", text: $state.fsFilterText)
                            .textFieldStyle(.plain)
                            .font(.system(size: 12))
                            .foregroundStyle(theme.ink)
                        if !state.fsFilterText.isEmpty {
                            Button { state.fsFilterText = "" } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(theme.faint)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 9)
                    .frame(width: 180, height: 30)
                    .background(theme.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(theme.line, lineWidth: 1))
                }

                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        ForEach(FsQuickJump.presets) { preset in
                            StoreCategoryButton(
                                title: preset.title,
                                isSelected: state.fsCurrentPath == preset.path
                            ) {
                                state.fsFilterText = ""
                                state.loadFsDirectory(preset.path)
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 12)

            KettuHairline()

            if state.isFsTransferring {
                HStack(spacing: 12) {
                    ProgressView(value: state.fsProgress).frame(width: 170)
                    Text(state.fsStatusText)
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

            if !state.ftpReadyLive && !state.fsLoadedOnce {
                VStack(spacing: 10) {
                    Image(systemName: "wifi.exclamationmark")
                        .font(.system(size: 32, weight: .light))
                        .foregroundStyle(theme.muted)
                    Text("未连接到主机 FTP（端口 \(String(state.ftpPort))）")
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(theme.ink)
                    Button("连接") {
                        Task {
                            await state.refreshDeviceStatus()
                            state.loadFsDirectory(state.fsCurrentPath)
                        }
                    }
                    .buttonStyle(KettuButtonStyle(variant: .primary))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 0) {
                        HStack(spacing: 0) {
                            Text("名称")
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Text("大小")
                                .frame(width: 90, alignment: .trailing)
                                .padding(.trailing, 12)
                            Text("操作")
                                .frame(width: 128, alignment: .trailing)
                        }
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(theme.faint)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)

                        KettuHairline()

                        if state.isLoadingFs && state.fsEntries.isEmpty {
                            ProgressView()
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 48)
                        } else if state.filteredFsEntries.isEmpty {
                            Text(state.fsFilterText.isEmpty ? "当前目录为空" : "无匹配结果")
                                .font(.system(size: 12.5))
                                .foregroundStyle(theme.faint)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 44)
                        } else {
                            LazyVStack(spacing: 0) {
                                ForEach(state.filteredFsEntries) { entry in
                                    FileRowView(
                                        entry: entry,
                                        onOpen: {
                                            if entry.isDir {
                                                state.fsFilterText = ""
                                                state.loadFsDirectory(entry.path)
                                            } else if entry.isTextEditable {
                                                state.fsOpenTextFile(entry)
                                            }
                                        },
                                        onEdit: { state.fsOpenTextFile(entry) },
                                        onDownload: { state.fsDownloadEntry(entry) },
                                        onRename: { renameTarget = entry },
                                        onDelete: { deleteTarget = entry }
                                    )
                                    if entry.id != state.filteredFsEntries.last?.id {
                                        KettuHairline()
                                    }
                                }
                            }
                        }
                    }
                    .background(theme.card, in: RoundedRectangle(cornerRadius: 11, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .strokeBorder(isDropTargeted ? theme.ink.opacity(0.45) : theme.line, lineWidth: isDropTargeted ? 2 : 1)
                    )
                    .padding(.horizontal, 24)
                    .padding(.vertical, 14)
                }
                .onDrop(of: [.fileURL], isTargeted: $isDropTargeted, perform: handleDropUpload)

                KettuHairline()

                HStack {
                    Text("\(state.filteredFsEntries.count) 项 · 支持直接拖入文件或文件夹上传")
                        .font(.system(size: 11.5))
                        .foregroundStyle(theme.faint)
                    Spacer()
                    Text(state.fsCurrentPath)
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(theme.faint)
                        .textSelection(.enabled)
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 9)
            }
        }
        .sheet(isPresented: $showMkdirSheet) {
            FileNameSheet(
                title: "新建文件夹",
                subtitle: "在 \(state.fsCurrentPath) 下创建文件夹",
                placeholder: "输入文件夹名称",
                initialValue: "",
                confirmTitle: "创建",
                onCancel: { showMkdirSheet = false },
                onConfirm: { name in
                    showMkdirSheet = false
                    state.fsCreateFolder(name: name)
                }
            )
            .environment(\.kettu, theme)
        }
        .sheet(item: $renameTarget) { entry in
            FileNameSheet(
                title: "重命名",
                subtitle: "修改 \(entry.name) 的名称",
                placeholder: "输入新名称",
                initialValue: entry.name,
                confirmTitle: "保存",
                onCancel: { renameTarget = nil },
                onConfirm: { newName in
                    renameTarget = nil
                    state.fsRenameEntry(entry, newName: newName)
                }
            )
            .environment(\.kettu, theme)
        }
        .sheet(item: $deleteTarget) { entry in
            FileDeleteSheet(
                entry: entry,
                onCancel: { deleteTarget = nil },
                onConfirm: {
                    deleteTarget = nil
                    state.fsDeleteEntry(entry)
                }
            )
            .environment(\.kettu, theme)
        }
        .sheet(isPresented: Binding(
            get: { state.fsEditingPath != nil },
            set: { if !$0 { state.fsEditingPath = nil } }
        )) {
            FileTextEditorSheet()
                .environmentObject(state)
                .environment(\.kettu, theme)
        }
        .onAppear {
            if !state.fsLoadedOnce && state.ftpReadyLive && !state.isLoadingFs {
                state.loadFsDirectory(state.fsCurrentPath)
            }
        }
    }

    private func handleDropUpload(_ providers: [NSItemProvider]) -> Bool {
        guard state.ftpReadyLive && !state.isFsTransferring else { return false }
        var collected: [URL] = []
        let group = DispatchGroup()
        let lock = NSLock()
        for p in providers {
            if p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                group.enter()
                p.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { data, _ in
                    defer { group.leave() }
                    if let d = data as? Data, let u = URL(dataRepresentation: d, relativeTo: nil) {
                        lock.lock(); collected.append(u); lock.unlock()
                    } else if let u = data as? URL {
                        lock.lock(); collected.append(u); lock.unlock()
                    }
                }
            }
        }
        group.notify(queue: .main) {
            if !collected.isEmpty { state.fsUploadLocalURLs(collected) }
        }
        return true
    }
}

struct FileRowView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    let entry: FileEntry
    let onOpen: () -> Void
    let onEdit: () -> Void
    let onDownload: () -> Void
    let onRename: () -> Void
    let onDelete: () -> Void
    @State private var isHovered = false

    private var iconName: String {
        if entry.isDir { return "folder.fill" }
        if entry.isTextEditable { return "doc.text" }
        return "doc"
    }

    private var iconColor: Color {
        if entry.isDir { return theme.info }
        if entry.isTextEditable { return theme.ok }
        return theme.muted
    }

    var body: some View {
        HStack(spacing: 0) {
            HStack(spacing: 9) {
                Image(systemName: iconName)
                    .font(.system(size: 13.5))
                    .foregroundStyle(iconColor)
                    .frame(width: 17)
                Text(entry.name)
                    .font(.system(size: 13))
                    .foregroundStyle(theme.ink)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Text(entry.isDir ? "文件夹" : formatBytes(entry.size))
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(theme.muted)
                .frame(width: 90, alignment: .trailing)
                .padding(.trailing, 12)

            HStack(spacing: 2) {
                if entry.isTextEditable {
                    KettuIconButton(
                        systemName: "pencil",
                        helpText: "编辑",
                        disabled: state.isFsTransferring,
                        action: onEdit
                    )
                }
                KettuIconButton(
                    systemName: "arrow.down.circle",
                    helpText: "下载",
                    disabled: state.isFsTransferring,
                    action: onDownload
                )
                KettuIconButton(
                    systemName: "character.cursor.ibeam",
                    helpText: "重命名",
                    disabled: state.isFsTransferring,
                    action: onRename
                )
                KettuIconButton(
                    systemName: "trash",
                    helpText: "删除",
                    disabled: state.isFsTransferring,
                    action: onDelete
                )
            }
            .frame(width: 128, alignment: .trailing)
            .opacity(isHovered ? 1 : 0.35)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 7)
        .background(isHovered ? theme.cardHover : .clear)
        .contentShape(Rectangle())
        .onHover { isHovered = $0 }
        .onTapGesture { onOpen() }
        .contextMenu {
            if entry.isDir {
                Button("打开") { onOpen() }
            } else if entry.isTextEditable {
                Button("编辑文本") { onEdit() }
            }
            Button("下载到本地…") { onDownload() }
            Button("重命名…") { onRename() }
            Divider()
            Button("删除", role: .destructive) { onDelete() }
        }
    }
}

struct FileTextEditorSheet: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(state.fsEditingName)
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(theme.ink)
                    Text(state.fsEditingPath ?? "")
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(theme.faint)
                }
                Spacer()
                Button("关闭") { state.fsEditingPath = nil }
                    .buttonStyle(KettuButtonStyle(variant: .ghost, compact: true))
            }

            TextEditor(text: $state.fsEditingText)
                .font(.system(size: 12.5, design: .monospaced))
                .foregroundStyle(theme.ink)
                .scrollContentBackground(.hidden)
                .padding(8)
                .frame(height: 300)
                .background(theme.sheet, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(theme.line, lineWidth: 1))

            KettuHairline()

            HStack {
                Spacer()
                Button("取消") { state.fsEditingPath = nil }
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Button(state.isSavingFsText ? "保存中…" : "保存到主机") {
                    state.fsSaveTextFile()
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
                .disabled(state.isSavingFsText)
            }
        }
        .padding(20)
        .frame(width: 560)
        .background(theme.surface)
    }
}

struct FileNameSheet: View {
    @Environment(\.kettu) private var theme
    let title: String
    let subtitle: String
    let placeholder: String
    let initialValue: String
    let confirmTitle: String
    let onCancel: () -> Void
    let onConfirm: (String) -> Void
    @State private var text = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title)
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(theme.ink)
            Text(subtitle)
                .font(.system(size: 12))
                .foregroundStyle(theme.muted)

            KettuTextField(placeholder: placeholder, text: $text, monospaced: true)
                .onAppear { text = initialValue }

            KettuHairline()

            HStack {
                Spacer()
                Button("取消", action: onCancel)
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Button(confirmTitle) { onConfirm(text) }
                    .buttonStyle(KettuButtonStyle(variant: .primary))
                    .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 360)
        .background(theme.surface)
    }
}

struct FileDeleteSheet: View {
    @Environment(\.kettu) private var theme
    let entry: FileEntry
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(entry.isDir ? "删除文件夹" : "删除文件")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(theme.ink)
            Text(entry.isDir
                 ? "确认递归删除 \(entry.path) 及其内部所有内容？此操作不可撤销。"
                 : "确认删除 \(entry.path)？此操作不可撤销。")
                .font(.system(size: 12.5))
                .foregroundStyle(theme.muted)
                .fixedSize(horizontal: false, vertical: true)

            KettuHairline()

            HStack {
                Spacer()
                Button("取消", action: onCancel)
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Button("删除", action: onConfirm)
                    .buttonStyle(KettuButtonStyle(variant: .destructive))
            }
        }
        .padding(20)
        .frame(width: 380)
        .background(theme.surface)
    }
}

// MARK: - Tab 6: Backup & Rollback

struct BackupView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.kettu) private var theme
    @State private var restoreTarget: BackupSnapshot?
    @State private var deleteTarget: BackupSnapshot?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Text("备份")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(theme.ink)
                Spacer()
                if !state.backupRoot.isEmpty {
                    Button("打开本地目录") {
                        NSWorkspace.shared.open(URL(fileURLWithPath: state.backupRoot))
                    }
                    .buttonStyle(KettuButtonStyle(variant: .ghost))
                }
                Button(state.isLoadingBackups ? "读取中…" : "刷新") {
                    Task {
                        await state.refreshDeviceStatus()
                        state.loadBackups()
                    }
                }
                .buttonStyle(KettuButtonStyle(variant: .secondary))
                .disabled(state.isLoadingBackups || state.isBackupBusy)

                Button("立即备份配置") {
                    state.createConfigBackup()
                }
                .buttonStyle(KettuButtonStyle(variant: .primary))
                .disabled(!state.ftpReadyLive || state.isBackupBusy)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 14)

            KettuHairline()

            if state.isBackupBusy {
                HStack(spacing: 12) {
                    ProgressView(value: state.backupProgress).frame(width: 170)
                    Text(state.backupStatusText)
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

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    KettuPanel {
                        HStack {
                            Text("主机配置快照（/config 与 /kaihen）")
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundStyle(theme.ink)
                            Spacer()
                            if !state.ftpReadyLive {
                                KettuChip(label: "未连接 FTP（端口 \(String(state.ftpPort))）", tint: theme.warn)
                            }
                        }

                        if state.configBackups.isEmpty {
                            Text("暂无配置快照，连接主机 FTP 后可一键备份。")
                                .font(.system(size: 12.5))
                                .foregroundStyle(theme.faint)
                                .padding(.vertical, 10)
                        } else {
                            VStack(spacing: 0) {
                                ForEach(state.configBackups) { snap in
                                    BackupRowView(
                                        snap: snap,
                                        actionLabel: "恢复到主机",
                                        actionVariant: .secondary,
                                        ftpReady: state.ftpReadyLive,
                                        busy: state.isBackupBusy,
                                        onRestore: { restoreTarget = snap },
                                        onDelete: { deleteTarget = snap }
                                    )
                                    if snap.id != state.configBackups.last?.id {
                                        KettuHairline()
                                    }
                                }
                            }
                        }
                    }

                    KettuPanel {
                        Text("软件更新自动回滚快照")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(theme.ink)

                        if state.rollbackBackups.isEmpty {
                            Text("暂无回滚快照，在软件商店更新或重装软件时会自动保留旧版。")
                                .font(.system(size: 12.5))
                                .foregroundStyle(theme.faint)
                                .padding(.vertical, 10)
                        } else {
                            VStack(spacing: 0) {
                                ForEach(state.rollbackBackups) { snap in
                                    BackupRowView(
                                        snap: snap,
                                        actionLabel: "回滚",
                                        actionVariant: .warning,
                                        ftpReady: state.ftpReadyLive,
                                        busy: state.isBackupBusy,
                                        onRestore: { restoreTarget = snap },
                                        onDelete: { deleteTarget = snap }
                                    )
                                    if snap.id != state.rollbackBackups.last?.id {
                                        KettuHairline()
                                    }
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 16)
            }
        }
        .sheet(item: $restoreTarget) { snap in
            BackupRestoreConfirmSheet(
                snap: snap,
                onCancel: { restoreTarget = nil },
                onConfirm: {
                    restoreTarget = nil
                    state.restoreBackup(snap)
                }
            )
            .environment(\.kettu, theme)
        }
        .sheet(item: $deleteTarget) { snap in
            BackupDeleteConfirmSheet(
                snap: snap,
                onCancel: { deleteTarget = nil },
                onConfirm: {
                    deleteTarget = nil
                    state.deleteBackup(snap)
                }
            )
            .environment(\.kettu, theme)
        }
        .onAppear {
            state.loadBackups()
        }
    }
}

struct BackupRowView: View {
    @Environment(\.kettu) private var theme
    let snap: BackupSnapshot
    let actionLabel: String
    let actionVariant: KettuButtonVariant
    let ftpReady: Bool
    let busy: Bool
    let onRestore: () -> Void
    let onDelete: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 7) {
                    Text(snap.title)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(theme.ink)
                    if snap.kind == "rollback" && !snap.version.isEmpty {
                        KettuChip(label: snap.version)
                    } else if snap.kind == "config" {
                        KettuChip(label: "SHA-256", tint: theme.ok)
                    }
                }
                Text("\(snap.createdAt) · \(snap.fileCount) 个文件 · \(formatBytes(snap.totalBytes))")
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(theme.faint)
            }
            Spacer()
            Button(actionLabel, action: onRestore)
                .buttonStyle(KettuButtonStyle(variant: actionVariant, compact: true))
                .disabled(!ftpReady || busy)
            Button("删除", action: onDelete)
                .buttonStyle(KettuButtonStyle(variant: .destructive, compact: true))
                .disabled(busy)
        }
        .padding(.vertical, 9)
    }
}

struct BackupRestoreConfirmSheet: View {
    @Environment(\.kettu) private var theme
    let snap: BackupSnapshot
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(snap.kind == "rollback" ? "回滚 \(snap.title)" : "恢复 \(snap.title)")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(theme.ink)

            Text("将校验 \(snap.fileCount) 个文件的 SHA-256 并按原路径写回主机，覆盖同名文件。")
                .font(.system(size: 12.5))
                .foregroundStyle(theme.muted)

            if !snap.paths.isEmpty {
                ScrollView {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(snap.paths, id: \.self) { p in
                            Text(p)
                                .font(.system(size: 11.5, design: .monospaced))
                                .foregroundStyle(theme.ink)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .padding(10)
                }
                .frame(maxHeight: 160)
                .background(theme.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(theme.line, lineWidth: 1))
            }

            KettuHairline()

            HStack {
                Spacer()
                Button("取消", action: onCancel)
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Button(snap.kind == "rollback" ? "确认回滚" : "恢复到主机", action: onConfirm)
                    .buttonStyle(KettuButtonStyle(variant: snap.kind == "rollback" ? .warning : .primary))
            }
        }
        .padding(20)
        .frame(width: 460)
        .background(theme.surface)
    }
}

struct BackupDeleteConfirmSheet: View {
    @Environment(\.kettu) private var theme
    let snap: BackupSnapshot
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("删除本地备份")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(theme.ink)
            Text("确认从 Mac 删除「\(snap.title)」？此操作仅删除本地备份，不影响主机。")
                .font(.system(size: 12.5))
                .foregroundStyle(theme.muted)
                .fixedSize(horizontal: false, vertical: true)
            KettuHairline()
            HStack {
                Spacer()
                Button("取消", action: onCancel)
                    .buttonStyle(KettuButtonStyle(variant: .secondary))
                Button("删除", action: onConfirm)
                    .buttonStyle(KettuButtonStyle(variant: .destructive))
            }
        }
        .padding(20)
        .frame(width: 380)
        .background(theme.surface)
    }
}
