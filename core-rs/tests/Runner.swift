import Foundation

// Run in a temporary app bundle with the production Resources layout.
@main
struct Runner {
    static func main() async throws {
        let runner = EngineRunner()
        if CommandLine.arguments.contains("--missing") {
            do {
                _ = try await runner.runJSON(UsbProbeResponse.self, args: ["usb-probe"],
                                             switchIP: "", ftpPort: 5000)
                fatalError("Expected missing core error")
            } catch EngineError.coreNotFound { return }
        }
        if CommandLine.arguments.contains("--fixture") {
            try await fixture(runner)
            return
        }
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appendingPathComponent("a b.nsz")
        let bytes = Data("sample".utf8)
        try bytes.write(to: file)
        let key = root.appendingPathComponent("empty test.keys")
        try Data().write(to: key)
        let status = try await runner.runJSON(DeviceStatusResponse.self, args: ["device-status"],
                                              switchIP: "", ftpPort: 5001, keysPath: "  \(key.path)  ")
        precondition(status.keysFound && status.keysPath == key.path)
        precondition(status.ftpIp == "" && status.ftpPort == 5001)
        let result = try await runner.runJSON(InspectResponse.self, args: ["inspect", file.path],
                                              switchIP: "", ftpPort: 5000)
        precondition(result.items.first?.recommendedName == "AB.nsz")
        let done = try await runner.runStream(args: ["split", file.path, root.path, "--fat32"],
                                              switchIP: "", ftpPort: 5000) { event in
            precondition(["split_start", "progress", "done"].contains(event.event ?? ""))
        }
        precondition(done?.event == "done" && done?.outputs?.count == 1)
        let part = try Data(contentsOf: URL(fileURLWithPath: done!.outputs![0].path))
        precondition(part == bytes)
        do {
            _ = try await runner.runJSON(StreamEvent.self, args: ["fs-delete", "/"],
                                         switchIP: "", ftpPort: 5000)
            fatalError("Expected root deletion guard")
        } catch EngineError.processFailed(let message) {
            precondition(message.contains("根目录"))
        }
        do {
            _ = try await runner.runStream(args: ["fs-upload", "/", file.path],
                                           switchIP: "", ftpPort: 5000) { event in
                precondition(event.event == "start" || event.event == "error")
            }
            fatalError("Expected an error for empty FTP host")
        } catch EngineError.processFailed(let message) {
            precondition(message == "未设置主机地址")
        }
        print("EngineRunner arguments, JSON and stream success/error OK")
    }

    static func fixture(_ runner: EngineRunner) async throws {
        let last = try await runner.runStream(args: ["diagnostics"], switchIP: "", ftpPort: 5000) { _ in }
        precondition(last?.event == "done" && last?.written == 1)
        for name in ["truncated", "malformed"] {
            do {
                _ = try await runner.runStream(args: [name], switchIP: "", ftpPort: 5000) { _ in }
                fatalError("Invalid stream accepted")
            } catch EngineError.decodeFailed { }
        }
        do {
            _ = try await runner.runStream(args: ["cancel"], switchIP: "", ftpPort: 5000) { event in
                if event.event == "start" { runner.cancelActive() }
            }
            fatalError("Cancellation went undetected")
        } catch EngineError.processFailed(let message) {
            precondition(message == "任务已取消")
        }
        print("EngineRunner large stderr, final line without LF, truncated/malformed streams and cancellation OK")
    }
}
