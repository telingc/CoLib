import Foundation

// Preserve unrelated tables and user-specified timeouts. Refuse ambiguous
// inline transports rather than write a second connection with the same name.
func mergeTOML(_ input: String, origin: String, token: String, version: String, paired: Bool = false) throws -> String {
    let eol = input.contains("\r\n") ? "\r\n" : "\n"
    let text = input.replacingOccurrences(of: "\r\n", with: "\n")
    let endpoint = "url = \"\(origin)/mcp\""
    let headers = """
    Authorization = "Bearer \(token)"
    X-CoLib-Client = "Codex"
    X-CoLib-Platform = "macOS"
    X-CoLib-Version = "\(version)"
    """ + (paired ? "\nX-CoLib-Board = \"local\"" : "")
    var seen = Set<String>()
    var current = ""
    var rows = [String]()
    // Ignore [table] examples in prompts and quoted strings when scanning.
    let strings = try NSRegularExpression(pattern:
        ####"\x22{3}.*?(?<!\\)"{3,5}|'''.*?'{3,5}|"(?:\\.|[^"\\\n])*"|'[^'\n]*'|#[^\n]*"####,
        options: .dotMatchesLineSeparators)
    var visible = text as NSString
    for entry in strings.matches(in: text, range: NSRange(text.startIndex..., in: text)).reversed() {
        let value = visible.substring(with: entry.range)
        if value.hasPrefix("#") || value.contains("\n") || value.hasPrefix("\"\"\"") || value.hasPrefix("'''") {
            let mask = value.filter { $0 == "\n" }
            visible = visible.replacingCharacters(in: entry.range, with: mask) as NSString
        }
    }
    let manual = "Codex 中有自定义 CoLib 连接，已保留原配置。请检查 config.toml。"
    for (line, raw) in zip(text.components(separatedBy: "\n"), (visible as String).components(separatedBy: "\n")) {
        let key = raw.replacingOccurrences(of: #"[ \t"']"#, with: "", options: .regularExpression)
        if key.hasPrefix("[") && key.hasSuffix("]") {
            current = key
            if ["[mcp_servers.colib]", "[mcp_servers.colib.http_headers]"].contains(key) {
                try check(seen.insert(key).inserted, manual)
                rows += [line, key.hasSuffix(".http_headers]") ? headers : endpoint]
                continue
            }
        }
        let field = String(key.prefix { $0 != "=" }).lowercased()
        if key.contains("=") {
            if current.isEmpty && (field == "mcp_servers" || field == "mcp_servers.colib" || field.hasPrefix("mcp_servers.colib.")) ||
                current == "[mcp_servers]" && (field == "colib" || field.hasPrefix("colib.")) {
                throw SetupError(manual)
            }
            if current == "[mcp_servers.colib]" {
                if ["url", "bearer_token_env_var"].contains(field) { continue }
                try check(!["command", "args", "http_headers", "env_http_headers"].contains(field)
                          && !field.hasPrefix("http_headers.") && !field.hasPrefix("env_http_headers."), manual)
            }
            if current == "[mcp_servers.colib.http_headers]" &&
                ["authorization", "x-colib-client", "x-colib-platform", "x-colib-version", "x-colib-board"].contains(field) {
                continue
            }
        }
        rows.append(line)
    }
    while rows.last == "" { rows.removeLast() }
    if !seen.contains("[mcp_servers.colib]") {
        if !rows.isEmpty { rows.append("") }
        rows += ["[mcp_servers.colib]", endpoint, "startup_timeout_sec = 10", "tool_timeout_sec = 30"]
    }
    if !seen.contains("[mcp_servers.colib.http_headers]") {
        rows += ["[mcp_servers.colib.http_headers]", headers]
    }
    return (rows.joined(separator: "\n") + "\n").replacingOccurrences(of: "\n", with: eol)
}

struct Profile {
    let home: URL
    let server: Server
    let files = FileManager.default
    var state: URL { home.appendingPathComponent(".colib") }
    var credentials: URL { state.appendingPathComponent("credentials.json") }
    var pending: URL { state.appendingPathComponent("mac-pending.json") }
    var install: URL { state.appendingPathComponent("installation.json") }
    var codex: URL {
        if let path = ProcessInfo.processInfo.environment["CODEX_HOME"], path.hasPrefix("/") {
            return URL(fileURLWithPath: path, isDirectory: true)
        }
        return home.appendingPathComponent(".codex")
    }
    var gemini: URL { home.appendingPathComponent(".gemini/config/plugins/colib") }
    var agent: URL { home.appendingPathComponent("Library/LaunchAgents/org.colib.client-check.plist") }
    var cli: URL? {
        let paths = ["/Applications/Codex.app/Contents/Resources/codex",
                     home.path + "/Applications/Codex.app/Contents/Resources/codex",
                     "/opt/homebrew/bin/codex", "/usr/local/bin/codex"]
        return paths.first { files.isExecutableFile(atPath: $0) }.map { URL(fileURLWithPath: $0) }
    }

    func safe(_ file: URL) throws {
        try check((try? files.destinationOfSymbolicLink(atPath: file.path)) == nil, "请先确认链接指向的配置文件 \(file.lastPathComponent)。")
    }

    func read(_ file: URL) throws -> Data? {
        try safe(file)
        return files.fileExists(atPath: file.path) ? try Data(contentsOf: file) : nil
    }

    func write(_ data: Data, _ file: URL) throws {
        try safe(file)
        try files.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true,
                                  attributes: [.posixPermissions: 0o700])
        try data.write(to: file, options: .atomic)
        try files.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }

    func validate(_ item: Object) throws -> (member: String, token: String) {
        guard let member = item["member_id"] as? String, let token = item["token"] as? String,
              item["url"] as? String == server.origin, member.matches("[a-z0-9_-]{1,32}"),
              token.matches("clb_\(member)_[0-9a-f]{40}") else {
            throw SetupError("本机账号或站点不匹配，已保留原配置。")
        }
        return (member, token)
    }

    func startPairing(ticket: Ticket, existing: Data?) throws -> Data {
        if let existing {
            let old = try validate(existing.object())
            try check(old.member == ticket.member, "本机已连接其他账号，未作更改。")
        }
        let token = "clb_" + ticket.member + "_" + (try randomHex(20))
        return try encoded(["url": server.origin, "member_id": ticket.member, "token": token,
                            "joined_with": ticket.code.digest])
    }

    func configure(_ bundle: Object, version: String, account: Data, client: String,
                   checksum: String) throws -> (changes: [URL: Data], plugin: Bool) {
        let (member, token) = try validate(account.object())
        var changes = [URL: Data]()
        var plugin = false
        guard ["Both", "Codex", "Antigravity"].contains(client),
              let skill = bundle["skill"] as? [String: String], skill["SKILL.md"] != nil,
              let rules = skill["references/constitution.md"], let logo = bundle["logo"] as? String else {
            throw SetupError("客户端资源不完整。")
        }
        func addSkill(_ base: URL) throws {
            for (name, text) in skill {
                try check(!name.hasPrefix("/") && !name.contains("\\") && !name.split(separator: "/").contains(".."),
                          "插件文件路径无效。")
                let destination = base.appendingPathComponent("skills/colib-librarian/" + name)
                changes[destination] = Data(text.replacingOccurrences(of: "{{member_id}}", with: member).utf8)
            }
        }
        func manifest(_ name: String) throws -> Data {
            guard let data = bundle[name] as? Object else { throw SetupError("缺少插件清单。") }
            return try encoded(data)
        }
        // Do not run Apple's unconfigured xcode-select Python shim. A system
        // with no user-installed Python must keep the ordinary HTTP notebook.
        let python = ["/opt/homebrew/bin/python3", "/usr/local/bin/python3",
                      "/Library/Frameworks/Python.framework/Versions/Current/bin/python3"]
            .first { files.isExecutableFile(atPath: $0) }
        func localArgs(_ base: URL) -> [String] {
            ["-I", "-B", base.appendingPathComponent("skills/colib-librarian/scripts/workbench.py").path,
             "stdio", "--board", "--state-dir", state.path]
        }
        if client != "Antigravity" {
            let config = codex.appendingPathComponent("config.toml")
            guard var current = String(data: try read(config) ?? Data(), encoding: .utf8) else {
                throw SetupError("Codex 配置应为 UTF-8。")
            }
            if current.hasPrefix("\u{FEFF}") { current.removeFirst() }
            let oldPlugin = current.contains("colib@colib-team")
            let oldSkill = files.fileExists(atPath: codex.appendingPathComponent("skills/colib-librarian/SKILL.md").path)
            plugin = oldPlugin || (cli != nil && !oldSkill)
            try check(!plugin || cli != nil && !oldSkill, "请检查 Codex 插件和独立 Skill，避免重复安装。")
            var paired = false
            if let python = python {
                let base = plugin ? state.appendingPathComponent("marketplace/plugins/colib") : codex
                let encoder = JSONEncoder()
                encoder.outputFormatting = [.withoutEscapingSlashes]
                let command = String(decoding: try encoder.encode(python), as: UTF8.self)
                let args = String(decoding: try encoder.encode(localArgs(base)), as: UTF8.self)
                let eol = current.contains("\r\n") ? "\r\n" : "\n"
                let block = ["[mcp_servers.colib_local]", "command = " + command,
                             "args = " + args, "tool_timeout_sec = 100"].joined(separator: eol)
                let previous = block.replacingOccurrences(of: "\"--board\",", with: "")
                let policy = #"(?ms)^\s*\[\s*mcp_servers\s*\.\s*["']?colib(?:_local)?["']?\s*\][^\[]*?(?:enabled\s*=\s*false|(?:disabled|enabled)_tools\s*=)"#
                if current.range(of: policy, options: .regularExpression) != nil {
                    current = current.replacingOccurrences(of: block, with: previous)
                } else if !current.contains("colib_local") {
                    current += eol + block + eol
                    paired = true
                } else if current.contains(previous) || current.contains(block) {
                    current = current.replacingOccurrences(of: previous, with: block)
                    paired = true
                }
            }
            let merged = try mergeTOML(current, origin: server.origin, token: token,
                                       version: version, paired: paired)
            changes[config] = Data(merged.utf8)
            if plugin {
                let market = state.appendingPathComponent("marketplace")
                let base = market.appendingPathComponent("plugins/colib")
                changes[market.appendingPathComponent(".agents/plugins/marketplace.json")] = try manifest("catalog")
                changes[base.appendingPathComponent("plugin.json")] = try manifest("codex")
                changes[base.appendingPathComponent("assets/logo.svg")] = Data(logo.utf8)
                try addSkill(base)
            } else {
                try addSkill(codex)
            }
        }
        if client != "Codex" {
            var headers = ["Authorization": "Bearer " + token, "X-CoLib-Client": "Antigravity",
                           "X-CoLib-Platform": "macOS", "X-CoLib-Version": version]
            if python != nil { headers["X-CoLib-Board"] = "local" }
            let auth: Object = ["url": server.origin + "/mcp", "headers": headers]
            changes[gemini.appendingPathComponent("plugin.json")] = try manifest("antigravity")
            changes[gemini.appendingPathComponent("assets/logo.svg")] = Data(logo.utf8)
            changes[gemini.appendingPathComponent("rules/AGENTS.md")] = Data(rules.utf8)
            var servers: Object = ["colib": auth]
            if let python = python {
                servers["colib_local"] = ["command": python, "args": localArgs(gemini)] as Object
            }
            changes[gemini.appendingPathComponent("mcp_config.json")] = try encoded(["mcpServers": servers])
            try addSkill(gemini)
        }
        changes[install] = try encoded(["version": version, "client": client, "member_id": member,
                                        "bundle": checksum, "codex_mode": plugin ? "Plugin" : "Skill"])
        return (changes, plugin)
    }
}
