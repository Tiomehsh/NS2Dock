import Foundation

enum EngineError: LocalizedError {
    case scriptNotFound
    case processFailed(String)
    case decodeFailed(String)

    var errorDescription: String? {
        switch self {
        case .scriptNotFound:
            return "未找到核心脚本 ns2_rom_tool.py。"
        case .processFailed(let msg):
            return msg
        case .decodeFailed(let msg):
            return "解析返回数据失败：\(msg)"
        }
    }
}

final class EngineRunner: @unchecked Sendable {
    private let lock = NSLock()
    private var activeProcess: Process?

    static func resolveScriptURL() -> URL? {
        if let res = Bundle.main.url(forResource: "ns2_rom_tool", withExtension: "py") {
            return res
        }
        return nil
    }

    static func resolvePythonPath() -> String {
        for cand in ["/usr/bin/python3", "/opt/homebrew/bin/python3", "/usr/local/bin/python3"] {
            if FileManager.default.isExecutableFile(atPath: cand) {
                return cand
            }
        }
        return "/usr/bin/python3"
    }

    func cancelActive() {
        lock.lock()
        let proc = activeProcess
        lock.unlock()
        if let proc, proc.isRunning {
            proc.terminate()
        }
    }

    private func baseArgs(scriptPath: String, switchIP: String, ftpPort: Int, keysPath: String) -> [String] {
        var list = ["-u", scriptPath, "--ip", switchIP, "--port", String(ftpPort)]
        let trimmed = keysPath.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            list.append(contentsOf: ["--keys", trimmed])
        }
        return list
    }

    func runJSON<T: Decodable>(
        _ type: T.Type,
        args: [String],
        switchIP: String,
        ftpPort: Int,
        keysPath: String = ""
    ) async throws -> T {
        guard let scriptURL = Self.resolveScriptURL() else {
            throw EngineError.scriptNotFound
        }
        let fullArgs = baseArgs(scriptPath: scriptURL.path, switchIP: switchIP, ftpPort: ftpPort, keysPath: keysPath) + args
        return try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                let proc = Process()
                proc.executableURL = URL(fileURLWithPath: Self.resolvePythonPath())
                proc.arguments = fullArgs
                var env = ProcessInfo.processInfo.environment
                env["PYTHONUTF8"] = "1"
                env["LC_ALL"] = "en_US.UTF-8"
                proc.environment = env

                let outPipe = Pipe()
                let errPipe = Pipe()
                proc.standardOutput = outPipe
                proc.standardError = errPipe

                do {
                    try proc.run()
                } catch {
                    cont.resume(throwing: EngineError.processFailed(error.localizedDescription))
                    return
                }

                let outData = outPipe.fileHandleForReading.readDataToEndOfFile()
                let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
                proc.waitUntilExit()

                let outStr = String(data: outData, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                let errStr = String(data: errData, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                let lastLine = outStr.split(separator: "\n").last.map(String.init) ?? outStr

                if let data = lastLine.data(using: .utf8),
                   let evt = try? JSONDecoder().decode(StreamEvent.self, from: data),
                   evt.ok == false, let msg = evt.error, !msg.isEmpty {
                    cont.resume(throwing: EngineError.processFailed(msg))
                    return
                }

                if proc.terminationStatus != 0 {
                    let msg = !errStr.isEmpty ? errStr : (!lastLine.isEmpty ? lastLine : "返回错误码 \(proc.terminationStatus)")
                    cont.resume(throwing: EngineError.processFailed(msg))
                    return
                }

                guard let data = lastLine.data(using: .utf8) else {
                    cont.resume(throwing: EngineError.decodeFailed("空输出"))
                    return
                }
                do {
                    let decoded = try JSONDecoder().decode(T.self, from: data)
                    cont.resume(returning: decoded)
                } catch {
                    cont.resume(throwing: EngineError.decodeFailed(error.localizedDescription))
                }
            }
        }
    }

    func runStream(
        args: [String],
        switchIP: String,
        ftpPort: Int,
        keysPath: String = "",
        onEvent: @escaping @Sendable (StreamEvent) -> Void
    ) async throws -> StreamEvent? {
        guard let scriptURL = Self.resolveScriptURL() else {
            throw EngineError.scriptNotFound
        }
        let fullArgs = baseArgs(scriptPath: scriptURL.path, switchIP: switchIP, ftpPort: ftpPort, keysPath: keysPath) + args
        return try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                let proc = Process()
                proc.executableURL = URL(fileURLWithPath: Self.resolvePythonPath())
                proc.arguments = fullArgs
                var env = ProcessInfo.processInfo.environment
                env["PYTHONUTF8"] = "1"
                env["LC_ALL"] = "en_US.UTF-8"
                proc.environment = env

                let outPipe = Pipe()
                let errPipe = Pipe()
                proc.standardOutput = outPipe
                proc.standardError = errPipe

                self.lock.lock()
                self.activeProcess = proc
                self.lock.unlock()

                defer {
                    self.lock.lock()
                    if self.activeProcess === proc {
                        self.activeProcess = nil
                    }
                    self.lock.unlock()
                }

                do {
                    try proc.run()
                } catch {
                    cont.resume(throwing: EngineError.processFailed(error.localizedDescription))
                    return
                }

                var buffer = Data()
                var lastEvent: StreamEvent?
                var lastErrorMsg: String?

                let handle = outPipe.fileHandleForReading
                while true {
                    let chunk = handle.availableData
                    if chunk.isEmpty { break }
                    buffer.append(chunk)
                    while let nlIdx = buffer.firstIndex(of: 0x0A) {
                        let lineData = buffer.subdata(in: buffer.startIndex..<nlIdx)
                        buffer.removeSubrange(buffer.startIndex...nlIdx)
                        guard !lineData.isEmpty else { continue }
                        if let evt = try? JSONDecoder().decode(StreamEvent.self, from: lineData) {
                            lastEvent = evt
                            if evt.ok == false, let msg = evt.error {
                                lastErrorMsg = msg
                            }
                            onEvent(evt)
                        }
                    }
                }
                if !buffer.isEmpty, let evt = try? JSONDecoder().decode(StreamEvent.self, from: buffer) {
                    lastEvent = evt
                    if evt.ok == false, let msg = evt.error {
                        lastErrorMsg = msg
                    }
                    onEvent(evt)
                }

                let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
                proc.waitUntilExit()

                if let msg = lastErrorMsg {
                    cont.resume(throwing: EngineError.processFailed(msg))
                    return
                }
                if proc.terminationStatus != 0 {
                    let errStr = String(data: errData, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    let msg = !errStr.isEmpty ? errStr : (proc.terminationReason == .uncaughtSignal ? "任务已取消" : "执行失败（退出码 \(proc.terminationStatus)）")
                    cont.resume(throwing: EngineError.processFailed(msg))
                    return
                }
                cont.resume(returning: lastEvent)
            }
        }
    }
}
