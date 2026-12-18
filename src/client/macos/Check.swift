// Separate executable. Never shipped with the app and never touches a real profile.
import Foundation

// Deterministic URL loading system fixture. No DNS, real member or cloud URL.
final class InstallerFixture: URLProtocol {
    static var root: URL!
    static var tokenDigest: String?
    static var polls = 0
    static var exchanges = 0

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        precondition(url.host == "colib.invalid" && url.query == nil)
        var body = request.httpBody ?? Data()
        if let stream = request.httpBodyStream {
            stream.open()
            defer { stream.close() }
            var buffer = [UInt8](repeating: 0, count: 4096)
            while true {
                let count = stream.read(&buffer, maxLength: buffer.count)
                if count <= 0 { break }
                body.append(contentsOf: buffer.prefix(count))
            }
        }
        var status = 200
        let value: Data
        let fields = (try? body.object()) ?? [:]
        if url.path != "/mcp" { precondition(request.value(forHTTPHeaderField: "Authorization") == nil) }
        switch url.path {
        case "/api/pair":
            if fields["action"] as? String == "register_device" {
                precondition(fields["platform"] as? String == "macOS" && fields["proof"] == nil)
                value = try! encoded(["code": "A123456789"])
            } else {
                precondition(fields["action"] as? String == "check_device")
                Self.polls += 1
                status = Self.polls == 1 ? 202 : 200
                value = try! encoded(["kind": "device", "member_id": "fixture"])
            }
        case "/api/join":
            precondition((fields["invite"] as? String)?.hasPrefix("cld_fixture_") == true)
            if let digest = fields["token_hash"] as? String {
                Self.tokenDigest = digest
                Self.exchanges += 1
                // A lost activation response must never consume a second pairing.
                status = 502
            }
            value = try! encoded(["activated": false, "member_id": "fixture"])
        case "/mcp":
            let header = request.value(forHTTPHeaderField: "Authorization") ?? ""
            precondition(header.hasPrefix("Bearer ") && String(header.dropFirst(7)).digest == Self.tokenDigest)
            precondition(fields["method"] as? String == "tools/list")
            value = try! encoded(["result": ["tools": [["name": "dashboard"]]]])
        case "/install/release.json":
            value = try! Data(contentsOf: Self.root.appendingPathComponent("fixture.json"))
        case "/install/client.zip":
            value = try! Data(contentsOf: Self.root.appendingPathComponent("client.zip"))
        default: fatalError("Unexpected installer endpoint")
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: value)
        client?.urlProtocolDidFinishLoading(self)
    }
}

@main
enum Tests {
    static func main() async throws {
        umask(0o077)
        let files = FileManager.default
        let base = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
        InstallerFixture.root = base
        let home = base.appendingPathComponent("test-home")
        try files.createDirectory(at: home, withIntermediateDirectories: false)
        let server = try Server(origin: "https://colib.invalid", key: CommandLine.arguments[2], minimum: CommandLine.arguments[3])
        var metadata = try Data(contentsOf: base.appendingPathComponent("fixture.json")).object()
        let release = try server.verifyRelease(metadata, installed: "0.6.9")
        let zip = try Data(contentsOf: base.appendingPathComponent("client.zip"))
        let (bundle, checksum) = try server.unpack(zip, version: release.version, digest: release.digest)
        metadata["version"] = "9.9.9"
        precondition((try? server.verifyRelease(metadata, installed: nil)) == nil)
        precondition((try? server.unpack(zip + Data([0]), version: release.version, digest: release.digest)) == nil)
        let profile = Profile(home: home, server: server)
        precondition(profile.codex.path.hasPrefix(home.path + "/"))
        let pair = Pairing(proof: try randomHex(24), device: true)
        precondition(pair.challenge != pair.proof.digest)
        let ticket = Ticket(member: "fixture", code: "cld_fixture_" + pair.proof, replaces: false)
        let account = try profile.startPairing(ticket: ticket, existing: nil)
        let config = profile.codex.appendingPathComponent("config.toml")
        let prompt = "prompt = \"\"\"\n[mcp_servers.colib]\nurl = \"not a setting\"\n\"\"\"\n"
        let other = "[mcp_servers.lab]\nurl = \"https://other.invalid\"\n"
        try profile.write(Data((prompt + other).utf8), config)
        try profile.write(Data(), profile.codex.appendingPathComponent("skills/colib-librarian/SKILL.md"))
        let (changes, plugin) = try profile.configure(bundle, version: release.version, account: account,
                                                      client: "Both", checksum: checksum)
        precondition(!plugin)
        try profile.apply(changes, plugin: false)
        let content = try String(contentsOf: config, encoding: .utf8)
        precondition(content.hasPrefix(prompt + other))
        precondition(content.contains("X-CoLib-Platform = \"macOS\""))
        precondition(content.components(separatedBy: "Authorization =").count == 2)
        let second = try profile.configure(bundle, version: release.version, account: account,
                                           client: "Both", checksum: checksum)
        precondition(second.changes[config] == changes[config])
        let mode = try files.attributesOfItem(atPath: config.path)[.posixPermissions] as? NSNumber
        precondition(mode?.intValue == 0o600)
        let skill = try String(contentsOf: profile.gemini.appendingPathComponent("skills/colib-librarian/SKILL.md"),
                               encoding: .utf8)
        precondition(skill == "hello fixture")
        for base in [profile.codex, profile.gemini] {
            let directory = base.appendingPathComponent("skills/colib-librarian")
            for path in ["assets/colib.svg", "assets/colib-dark.svg",
                         "assets/review.html", "scripts/review.py", "scripts/inspect-notes.py",
                         "assets/workbench.gz.b64", "scripts/workbench.py",
                         "references/handwriting.md"] {
                let content = try String(contentsOf: directory.appendingPathComponent(path), encoding: .utf8)
                let expected = (bundle["skill"] as? [String: String])?[path]
                precondition(!content.isEmpty && content == expected?.replacingOccurrences(
                    of: "{{member_id}}", with: "fixture"))
            }
        }
        let special = "[mcp_servers.colib]\ncommand = \"custom\"\n"
        precondition((try? mergeTOML(special, origin: server.origin, token: "test", version: release.version)) == nil)
        let link = home.appendingPathComponent("test-link")
        try files.createSymbolicLink(at: link, withDestinationURL: config)
        precondition((try? profile.write(Data(), link)) == nil)
        print("Verified publisher signature, tamper checks, device key, Codex and Antigravity in temporary home")
        let code = try await server.register(pair)
        precondition(code == "A1234  56789")
        let initial = try await server.claim(pair)
        precondition(initial == nil)
        let approved = try await server.claim(pair)
        precondition(approved?.member == "fixture" && approved?.code == ticket.code)
        do {
            _ = try await profile.connect(approved, client: "Both")
            fatalError("Expected interrupted activation")
        } catch {
            precondition(files.fileExists(atPath: profile.pending.path))
            precondition(!files.fileExists(atPath: profile.credentials.path))
        }
        let recovered = try await profile.connect(nil, client: "Both")
        precondition(recovered == release.version && !files.fileExists(atPath: profile.pending.path))
        let original = try Data(contentsOf: profile.credentials)
        try profile.write(try encoded(["version":"0.6.9", "client":"Both"]),profile.install)
        let updated = try await profile.connect(nil, client: "Both", background: true)
        let after = try Data(contentsOf: profile.credentials)
        precondition(updated == recovered && original == after && InstallerFixture.exchanges == 1)
        print("Verified device pairing, interrupted activation, recovery and automatic update")
    }
}
