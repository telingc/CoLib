import SwiftUI
import AppKit

@main
enum Bootstrap {
    static func profile() throws -> Profile {
        let info = Bundle.main.infoDictionary ?? [:]
        let server = try Server(origin: info["CoLibOrigin"] as? String ?? "",
                                key: info["CoLibKey"] as? String ?? "",
                                minimum: info["CFBundleShortVersionString"] as? String ?? "")
        return Profile(home: FileManager.default.homeDirectoryForCurrentUser, server: server)
    }

    @MainActor static func main() {
        umask(0o077)
        if CommandLine.arguments.dropFirst().elementsEqual(["--check"]) {
            Task.detached {
                do {
                    let profile = try Bootstrap.profile()
                    guard let client = try profile.read(profile.install)?.object()["client"] as? String,
                          profile.files.fileExists(atPath: profile.credentials.path) else { exit(0) }
                    _ = try await profile.connect(nil, client: client, background: true)
                    exit(0)
                } catch { exit(1) }
            }
            dispatchMain()
        }
        CoLib.main()
    }
}

struct CoLib: App {
    var body: some Scene {
        Window("CoLib", id: "setup") {
            InstallerView()
                .frame(width: 446)
                .padding(32)
                .onAppear { NSApp.activate(ignoringOtherApps: true) }
        }
        .windowResizability(.contentSize)
        .commands { CommandGroup(replacing: .newItem) {} }
    }
}

@MainActor
final class Setup: ObservableObject {
    enum Step { case home, pairing, confirm, working, done, error }
    @Published var step: Step = .home
    @Published var client = "Codex"
    @Published var automatic = true
    @Published var code = ""
    @Published var help = ""
    @Published var account = ""
    @Published var resume = false
    @Published var ticket: Ticket?
    private var task: Task<Void, Never>?

    init() { restart() }

    func restart() {
        task?.cancel()
        task = nil
        ticket = nil
        account = ""
        code = ""
        step = .home
        do {
            let profile = try Bootstrap.profile()
            let receipt = try profile.read(profile.install)?.object()
            let exists = profile.files.fileExists(atPath: profile.home.appendingPathComponent(".gemini").path)
            let codex = profile.files.fileExists(atPath: profile.codex.path) || profile.cli != nil
            client = (receipt?["client"] as? String) ?? (exists ? (codex ? "Both" : "Antigravity") : "Codex")
            automatic = receipt == nil || profile.files.fileExists(atPath: profile.agent.path)
            if let current = try profile.read(profile.credentials) {
                account = try profile.validate(current.object()).member
            }
            resume = profile.files.fileExists(atPath: profile.pending.path)
            help = profile.server.origin
        } catch { fail(error) }
    }

    func fail(_ error: Error) {
        if Task.isCancelled { return }
        step = .error
        help = error.localizedDescription
    }

    func pair(device: Bool) {
        step = .pairing
        code = ""
        help = "正在生成配对码…"
        task = Task {
            do {
                let server = try Bootstrap.profile().server
                let pair = Pairing(proof: try randomHex(24), device: device)
                if device {
                    let number = try await server.register(pair)
                    try Task.checkCancellation()
                    code = number
                    help = "在已登录的看板中打开「我的设备 → 添加设备」，输入上面的配对码并核对平台。5 分钟内有效。"
                } else {
                    let number = pair.challenge.prefix(8).uppercased()
                    code = String(number.prefix(4)) + "  " + String(number.suffix(4))
                    help = "在收到邀请的浏览器里核对账号和配对码，然后确认连接。"
                    guard let url = URL(string: server.origin + "/join#pair_" + pair.challenge),
                          NSWorkspace.shared.open(url) else { throw SetupError("未能打开邀请页面。") }
                }
                let expiry = Date().addingTimeInterval(300)
                while Date() < expiry {
                    try await Task.sleep(nanoseconds: 2_000_000_000)
                    do {
                        guard let result = try await server.claim(pair) else { continue }
                        try Task.checkCancellation()
                        ticket = result
                        step = .confirm
                        return
                    } catch let error as URLError where error.code == .timedOut || error.code == .networkConnectionLost {
                        continue
                    }
                }
                throw SetupError("配对码已过期，请重新配对。")
            } catch { fail(error) }
        }
    }

    func install() {
        step = .working
        help = "正在核对签名并配置 \(client == "Both" ? "两款客户端" : client)…"
        task = Task {
            do {
                let profile = try Bootstrap.profile()
                let version = try await profile.connect(ticket, client: client)
                help = "本地组件已安装至 v\(version)。重启客户端，在新对话中说「打开 CoLib 看板」。"
                do { try profile.schedule(automatic) }
                catch { help += "\n" + error.localizedDescription }
                step = .done
            } catch { fail(error) }
        }
    }
}

struct InstallerView: View {
    @StateObject private var setup = Setup()
    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Label("CoLib", systemImage: "books.vertical.fill").font(.largeTitle.weight(.semibold))
            switch setup.step {
            case .home:
                Text(setup.help).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                Picker("安装到", selection: $setup.client) {
                    Text("Codex").tag("Codex")
                    Text("Antigravity").tag("Antigravity")
                    Text("两者").tag("Both")
                }.pickerStyle(.segmented)
                Toggle("自动更新本地组件（登录时及每 4 小时）", isOn: $setup.automatic)
                Divider()
                if setup.account.isEmpty {
                    if setup.resume {
                        Button("继续安装") { setup.install() }
                    }
                    Text("已有另一台电脑在使用 CoLib？选择「已有账号」，原设备会保持登录。")
                    HStack {
                        Button("已有账号") { setup.pair(device: true) }.buttonStyle(.borderedProminent)
                        Button("使用邀请") { setup.pair(device: false) }
                    }
                } else {
                    Text("已连接 @" + setup.account).font(.headline)
                    HStack {
                        Button("沿用本机账号并更新") { setup.install() }.buttonStyle(.borderedProminent)
                        Button("使用新邀请") { setup.pair(device: false) }
                        Button("重新配对") { setup.pair(device: true) }
                    }
                }
            case .pairing:
                if !setup.code.isEmpty {
                    Text(setup.code).font(.system(size: 33, weight: .medium, design: .monospaced)).textSelection(.enabled)
                }
                Text(setup.help)
                HStack {
                    ProgressView().controlSize(.small)
                    Text("等待确认").foregroundStyle(.secondary)
                    Spacer()
                    Button("取消") { setup.restart() }.keyboardShortcut(.cancelAction)
                }
            case .confirm:
                if let ticket = setup.ticket {
                    Text("确认连接 @" + ticket.member + "？").font(.title2.bold())
                    Text(ticket.replaces ? "此邀请会在激活后使这个账号的所有旧设备退出。仅在恢复账号时继续。" :
                            "请确认这是自己的账号。确认后，这台 Mac 将获得独立的登录凭据。")
                    HStack {
                        Button(ticket.replaces ? "确认替换并安装" : "确认安装") { setup.install() }
                            .buttonStyle(.borderedProminent)
                        Button("取消") { setup.restart() }.keyboardShortcut(.cancelAction)
                    }
                }
            case .working:
                HStack { ProgressView().controlSize(.small); Text(setup.help) }
            case .done:
                Label("安装完成", systemImage: "checkmark.circle").font(.headline)
                Text(setup.help)
                Button("完成") { NSApp.terminate(nil) }.keyboardShortcut(.defaultAction)
            case .error:
                Text("安装未完成").font(.headline)
                Text(setup.help).textSelection(.enabled)
                Button("返回") { setup.restart() }
            }
        }.fixedSize(horizontal: false, vertical: true)
    }
}
