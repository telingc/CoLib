// Separate executable. Never shipped with the app and never touches a real profile.
import Foundation

@main
enum Tests {
    static func main() throws {
        umask(0o077)
        let files = FileManager.default
        let base = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
        let home = base.appendingPathComponent("test-home")
        try files.createDirectory(at: home, withIntermediateDirectories: false)
        let server = try Server(origin: "https://colib.invalid", key: CommandLine.arguments[2], minimum: "0.6.9")
        var metadata = try Data(contentsOf: base.appendingPathComponent("fixture.json")).object()
        let release = try server.verifyRelease(metadata, installed: "0.6.8")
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
        let special = "[mcp_servers.colib]\ncommand = \"custom\"\n"
        precondition((try? mergeTOML(special, origin: server.origin, token: "test", version: release.version)) == nil)
        let link = home.appendingPathComponent("test-link")
        try files.createSymbolicLink(at: link, withDestinationURL: config)
        precondition((try? profile.write(Data(), link)) == nil)
        print("Verified publisher signature, tamper checks, device key, Codex and Antigravity in temporary home")
    }
}
