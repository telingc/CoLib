import Foundation

struct Command {
    static func run(_ path: String, _ args: [String], environment: [String: String]? = nil,
                    cwd: URL? = nil, timeout: Double = 45) throws -> (Int32, Data) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = args
        process.currentDirectoryURL = cwd
        process.environment = environment ?? ProcessInfo.processInfo.environment
        let pipe = Pipe()
        process.standardInput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        process.standardOutput = pipe
        try process.run()
        DispatchQueue.global().asyncAfter(deadline: .now() + timeout) {
            if process.isRunning { process.terminate() }
        }
        let output = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return (process.terminationStatus, output)
    }
}

extension Profile {
    func addPlugin() throws {
        guard let binary = cli else { throw SetupError("未找到 Codex。") }
        var env = ProcessInfo.processInfo.environment
        env["CODEX_HOME"] = codex.path
        env["HOME"] = home.path
        env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
        func run(_ args: [String], field: String, expected: String) throws {
            let (status, result) = try Command.run(binary.path, ["plugin"] + args + ["--json"],
                                                   environment: env, cwd: state)
            guard status == 0, let data = try? result.object(), data[field] as? String == expected else {
                throw SetupError("未能安装 Codex 插件。请更新 Codex 后重试，或使用通用 ZIP 安装独立 Skill。")
            }
        }
        try run(["marketplace", "add", "./marketplace"], field: "marketplaceName", expected: "colib-team")
        try run(["add", "colib@colib-team"], field: "pluginId", expected: "colib@colib-team")
    }

    func apply(_ changes: [URL: Data], plugin: Bool) throws {
        let backup = state.appendingPathComponent("backups/" + UUID().uuidString)
        var undo: [(URL, Data?)] = []
        do {
            for (dest, data) in changes where dest != install {
                let previous = try read(dest)
                if data == previous { continue }
                if let previous {
                    let relative = dest.path.hasPrefix(home.path + "/")
                        ? String(dest.path.dropFirst(home.path.count + 1))
                        : dest.path.digest + "-" + dest.lastPathComponent
                    try write(previous, backup.appendingPathComponent(relative))
                }
                undo.append((dest, previous))
                try write(data, dest)
            }
            if plugin { try addPlugin() }
            if let receipt = changes[install] { try write(receipt, install) }
        } catch {
            for (dest, old) in undo.reversed() {
                if let old { try? write(old, dest) }
                else { try? files.removeItem(at: dest) }
            }
            throw error
        }
    }

    // Keep the device credential even if a host fails to install. A lost
    // activation reply is recoverable by verifying the staged token.
    func connect(_ ticket: Ticket?, client: String, background: Bool = false) async throws -> String {
        try files.createDirectory(at: state, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let fd = open(state.appendingPathComponent("mac-install.lock").path, O_CREAT | O_RDWR | O_NOFOLLOW, 0o600)
        guard fd >= 0 else { throw SetupError("无法打开本机安装目录。") }
        defer { close(fd) }
        try check(flock(fd, LOCK_EX | LOCK_NB) == 0, "本机正在更新，请稍后再试。")
        let previous = try read(credentials)
        let saved = try read(install)?.object()
        let last = saved?["version"] as? String
        let metadata = try await server.request("/install/release.json").object()
        let (version, hash) = try server.verifyRelease(metadata, installed: last)
        if background && last == version { return version }
        let archive = try await server.request("/install/client.zip", limit: 8 << 20)
        let (bundle, checksum) = try server.unpack(archive, version: version, digest: hash)
        let account: Data
        if let ticket {
            try check(!background, "请在 CoLib 窗口中确认账号。")
            account = try startPairing(ticket: ticket, existing: previous)
        } else if !background, let staged = try read(pending) {
            let candidate = try validate(staged.object())
            do {
                try await server.verify(candidate.token)
                account = staged
            } catch {
                guard let previous else { throw SetupError("配对尚未完成，请重新配对。") }
                account = previous
            }
        } else if let previous { account = previous }
        else { throw SetupError("请先配对本机。") }
        let (_, token) = try validate(account.object())
        let config = codex.appendingPathComponent("config.toml")
        let oldConfig = client == "Antigravity" ? nil : try read(config)
        let plan = try configure(bundle, version: version, account: account, client: client, checksum: checksum)
        if let ticket {
            try await server.activate(ticket)
            try write(account, pending)
            try await server.activate(ticket, token: token)
        }
        try await server.verify(token)
        try check(try read(credentials) == previous, "账号已变化，请重新打开 CoLib。")
        if previous != account {
            try write(account, credentials)
            try? files.removeItem(at: pending)
        }
        if client != "Antigravity" {
            try check(try read(config) == oldConfig, "安装时 Codex 配置有变化，已保留新配置，请沿用本机账号重试。")
        }
        try apply(plan.changes, plugin: plan.plugin)
        return version
    }

    func schedule(_ enabled: Bool) throws {
        let domain = "gui/\(getuid())"
        let label = agent.deletingPathExtension().lastPathComponent
        let ctl = "/bin/launchctl"
        try safe(agent)
        if files.fileExists(atPath: agent.path) {
            _ = try? Command.run(ctl, ["bootout", domain + "/" + label])
            try files.removeItem(at: agent)
        }
        if !enabled { return }
        guard let executable = Bundle.main.executableURL else { throw SetupError("无法定位安装器。") }
        let job: Object = ["Label": label, "ProgramArguments": [executable.path, "--check"],
                           "StartInterval": 14400, "RunAtLoad": true, "ProcessType": "Background",
                           "EnvironmentVariables": ["CODEX_HOME": codex.path]]
        try write(PropertyListSerialization.data(fromPropertyList: job, format: .xml, options: 0), agent)
        let result = try Command.run(ctl, ["bootstrap", domain, agent.path])
        if result.0 != 0 {
            try? files.removeItem(at: agent)
            throw SetupError("自动更新未启用，可在 CoLib 窗口中重新开启。")
        }
    }
}
