import AppKit
import SwiftUI

@main
struct NS2DockApp: App {
    @StateObject private var state = AppState()

    var body: some Scene {
        WindowGroup("NS2Dock") {
            ContentView()
                .environmentObject(state)
                .frame(minWidth: 960, minHeight: 640)
                .background(WindowDragConfigurator())
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1100, height: 740)
        .commands {
            CommandGroup(replacing: .newItem) {}
            CommandMenu("导航") {
                Button("安装游戏") { state.selectedTab = .install }
                    .keyboardShortcut("1", modifiers: .command)
                Button("拆包") { state.selectedTab = .split }
                    .keyboardShortcut("2", modifiers: .command)
                Button("游戏与 Mod") { state.selectedTab = .gamesMod }
                    .keyboardShortcut("3", modifiers: .command)
                Button("软件商店") { state.selectedTab = .store }
                    .keyboardShortcut("4", modifiers: .command)
                Button("相册") { state.selectedTab = .album }
                    .keyboardShortcut("5", modifiers: .command)
                Button("文件管理") { state.selectedTab = .files }
                    .keyboardShortcut("6", modifiers: .command)
                Button("备份") { state.selectedTab = .backup }
                    .keyboardShortcut("7", modifiers: .command)
            }
        }
    }
}

private struct WindowDragConfigurator: NSViewRepresentable {
    final class DragHostView: NSView {
        private var configured = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard !configured, let window else { return }
            configured = true
            window.isMovableByWindowBackground = true
        }
    }

    func makeNSView(context: Context) -> NSView {
        DragHostView()
    }

    func updateNSView(_ nsView: NSView, context: Context) {}
}
