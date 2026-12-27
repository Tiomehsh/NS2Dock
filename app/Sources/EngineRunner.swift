import Foundation

enum EngineError: LocalizedError {
    case coreNotFound
    case processFailed(String)
    case decodeFailed(String)

    var errorDescription: String? {
        switch self {
        case .coreNotFound:
            return "未找到可执行的核心引擎 ns2dock-core。"
        case .processFailed(let msg):
            return msg
        case .decodeFailed(let msg):
            return "解析返回数据失败：\(msg)"
        }
    }
}

// Drain diagnostics concurrently so a full stderr pipe cannot stall stdout.
// Only the reader writes message, and finish() waits for it before reading.
private final class Diagnostics: @unchecked Sendable {
    private let group = DispatchGroup()
    private var message = ""

    init(_ handle: FileHandle) {
        DispatchQueue.global(qos: .utility).async(group: group) { [self] in
            var tail = Data()
            while true {
                let bytes = handle.availableData
                if bytes.isEmpty { break }
                tail.append(bytes)
                if tail.count > 65536 { tail.removeFirst(tail.count - 65536) }
            }
            message = String(decoding: tail, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        }
    }

    func finish() -> String {
        group.wait()
        return message
    }
}

final class EngineRunner: @unchecked Sendable {
    private let lock = NSLock()
    private var activeProcess: Process?

    func cancelActive() {
        lock.lock()
        let proc = activeProcess
        lock.unlock()
        if let proc, proc.isRunning {
            proc.terminate()
        }
    }

    private func execute<T>(
        args: [String], switchIP: String, ftpPort: Int, keysPath: String,
        stream: Bool, read: @escaping (FileHandle) throws -> T
    ) async throws -> T {
        guard let core = Bundle.main.url(forResource: "ns2dock-core", withExtension: nil),
              FileManager.default.isExecutableFile(atPath: core.path) else {
            throw EngineError.coreNotFound
        }
        var options = ["--ip", switchIP, "--port", String(ftpPort)]
        let trimmed = keysPath.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { options += ["--keys", trimmed] }
        let fullArgs = options + args

        return try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                let proc = Process()
                proc.executableURL = core
                proc.arguments = fullArgs
                let output = Pipe()
                let errors = Pipe()
                proc.standardOutput = output
                proc.standardError = errors

                do {
                    try proc.run()
                } catch {
                    cont.resume(throwing: EngineError.processFailed(error.localizedDescription))
                    return
                }
                if stream {
                    self.lock.lock()
                    self.activeProcess = proc
                    self.lock.unlock()
                }
                let diagnostics = Diagnostics(errors.fileHandleForReading)
                // Both readers consume stdout to EOF, including on malformed input.
                let result = Result { try read(output.fileHandleForReading) }
                proc.waitUntilExit()
                let stderr = diagnostics.finish()
                if stream {
                    self.lock.lock()
                    if self.activeProcess === proc { self.activeProcess = nil }
                    self.lock.unlock()
                }
                if case .failure(EngineError.processFailed(let msg)) = result {
                    cont.resume(throwing: EngineError.processFailed(msg))
                } else if proc.terminationReason == .uncaughtSignal {
                    cont.resume(throwing: EngineError.processFailed("任务已取消"))
                } else if proc.terminationStatus != 0 {
                    let msg = stderr.isEmpty ? "执行失败（退出码 \(proc.terminationStatus)）" : stderr
                    cont.resume(throwing: EngineError.processFailed(msg))
                } else {
                    cont.resume(with: result)
                }
            }
        }
    }

    func runJSON<T: Decodable>(
        _ type: T.Type,
        args: [String],
        switchIP: String,
        ftpPort: Int,
        keysPath: String = ""
    ) async throws -> T {
        try await execute(args: args, switchIP: switchIP, ftpPort: ftpPort, keysPath: keysPath, stream: false) { handle in
            let output = handle.readDataToEndOfFile()
            guard let data = output.split(separator: 0x0A).last else {
                throw EngineError.decodeFailed("空输出")
            }
            let decoder = JSONDecoder()
            if let evt = try? decoder.decode(StreamEvent.self, from: data), evt.ok == false {
                throw EngineError.processFailed(evt.error ?? "执行失败")
            }
            do {
                return try decoder.decode(type, from: data)
            } catch {
                throw EngineError.decodeFailed(error.localizedDescription)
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
        try await execute(args: args, switchIP: switchIP, ftpPort: ftpPort, keysPath: keysPath, stream: true) { handle in
            let decoder = JSONDecoder()
            var buffer = Data()
            var last: StreamEvent?
            var failure: EngineError?

            func receive(_ line: Data) {
                guard !line.isEmpty else { return }
                do {
                    let event = try decoder.decode(StreamEvent.self, from: line)
                    if event.ok == false || event.event == "error" {
                        failure = .processFailed(event.error ?? "执行失败")
                    }
                    last = event
                    onEvent(event)
                } catch {
                    if failure == nil { failure = .decodeFailed(error.localizedDescription) }
                }
            }

            while true {
                let chunk = handle.availableData
                if chunk.isEmpty { break }
                buffer.append(chunk)
                while let end = buffer.firstIndex(of: 0x0A) {
                    receive(buffer[..<end])
                    buffer.removeSubrange(...end)
                }
            }
            receive(buffer)
            if let failure { throw failure }
            // split returns a done event without an ok field.
            guard last?.event == "done" else { throw EngineError.decodeFailed("缺少完成事件") }
            return last
        }
    }
}
