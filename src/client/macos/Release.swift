import Foundation
import CryptoKit
import Security

typealias Object = [String: Any]

struct SetupError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

func check(_ condition: Bool, _ message: String) throws {
    if !condition { throw SetupError(message) }
}

extension String {
    func matches(_ expression: String) -> Bool {
        range(of: "\\A(?:\(expression))\\z", options: .regularExpression) != nil
    }
    var digest: String { Data(utf8).digest }
}

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
    var digest: String { Data(SHA256.hash(data: self)).hex }
    func object() throws -> Object {
        guard let result = try JSONSerialization.jsonObject(with: self) as? Object else {
            throw SetupError("无法识别服务端返回的内容。")
        }
        return result
    }
}

func encoded(_ item: Object) throws -> Data {
    try JSONSerialization.data(withJSONObject: item, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
}

func randomHex(_ count: Int) throws -> String {
    var bytes = [UInt8](repeating: 0, count: count)
    try check(SecRandomCopyBytes(kSecRandomDefault, count, &bytes) == errSecSuccess, "无法生成设备凭据。")
    return Data(bytes).hex
}

private final class SameOrigin: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

struct Pairing {
    let proof: String
    let device: Bool
    var challenge: String { ((device ? "device:" : "") + proof).digest }
}

struct Ticket {
    let member: String
    let code: String
    let replaces: Bool
}

struct Server {
    let origin: String
    let publicKey: Data
    let minimum: String
    private let session: URLSession

    init(origin: String, key: String, minimum: String) throws {
        guard origin.matches(#"https://[A-Za-z0-9._-]+(?::[0-9]{1,5})?(?:/[a-zA-Z0-9_./~-]+)?"#),
              !origin.hasSuffix("/"), URL(string: origin)?.host != nil,
              let der = Data(base64Encoded: key), !der.isEmpty, minimum.matches(#"\d+\.\d+\.\d+"#) else {
            throw SetupError("安装器没有有效的站点与发布公钥。")
        }
        self.origin = origin
        self.minimum = minimum
        self.publicKey = der
        let config = URLSessionConfiguration.ephemeral
        #if SETUP_CHECK
        config.protocolClasses = [InstallerFixture.self]
        #endif
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 40
        config.httpShouldSetCookies = false
        config.urlCache = nil
        config.urlCredentialStorage = nil
        session = URLSession(configuration: config, delegate: SameOrigin(), delegateQueue: nil)
    }

    func request(_ path: String, _ body: Object? = nil, token: String? = nil,
                 limit: Int = 16384) async throws -> Data {
        guard let url = URL(string: origin + path) else { throw SetupError("站点地址无效。") }
        var request = URLRequest(url: url)
        if let value = body {
            request.httpMethod = "POST"
            request.httpBody = try encoded(value)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let token {
            request.setValue("Bearer " + token, forHTTPHeaderField: "Authorization")
            request.setValue("macOS", forHTTPHeaderField: "X-CoLib-Platform")
        }
        let (stream, response) = try await session.bytes(for: request)
        guard let http = response as? HTTPURLResponse else { throw SetupError("未能连接共学库。") }
        defer { stream.task.cancel() }
        switch http.statusCode {
        case 202 where path == "/api/pair":
            return Data(#"{"pending":true}"#.utf8)
        case 200: break
        case 410: throw SetupError("配对已过期，请重新配对。")
        case 401, 403: throw SetupError("本机账号无法连接，请用另一台设备授权或联系管理员。")
        case 429: throw SetupError("配对请求较多，请稍后再试。")
        default: throw SetupError("未能完成请求（HTTP \(http.statusCode)），请稍后重试。")
        }
        var data = Data()
        for try await byte in stream {
            try check(data.count < limit, "返回内容超出限制。")
            data.append(byte)
        }
        return data
    }

    func register(_ pair: Pairing) async throws -> String {
        let result = try await request("/api/pair", [
            "action": "register_device", "challenge": pair.challenge, "platform": "macOS"
        ]).object()
        guard let code = result["code"] as? String, code.matches("[A-F0-9]{10}") else {
            throw SetupError("配对码无效，请重试。")
        }
        return String(code.prefix(5)) + "  " + String(code.suffix(5))
    }

    func claim(_ pair: Pairing) async throws -> Ticket? {
        let data = try await request("/api/pair", [
            "action": pair.device ? "check_device" : "claim", "proof": pair.proof
        ]).object()
        if data["pending"] as? Bool == true { return nil }
        guard let member = data["member_id"] as? String, member.matches("[a-z0-9_-]{1,32}"),
              let kind = data["kind"] as? String,
              pair.device ? (kind == "device") : ["join", "replace", "restore"].contains(kind) else {
            throw SetupError("无法确认账号。")
        }
        return Ticket(member: member, code: (pair.device ? "cld_" : "clp_") + member + "_" + pair.proof,
                      replaces: kind == "replace")
    }

    func activate(_ ticket: Ticket, token: String? = nil) async throws {
        var body: Object = ["invite": ticket.code]
        if let token { body["token_hash"] = token.digest }
        let data = try await request("/api/join", body).object()
        try check(data["member_id"] as? String == ticket.member && data["activated"] as? Bool == (token != nil),
                  "配对账号不一致。")
    }

    func verify(_ token: String) async throws {
        let data = try await request("/mcp", [
            "jsonrpc": "2.0", "method": "tools/list", "params": Object(), "id": 1
        ], token: token, limit: 2 << 20).object()
        let tools = (data["result"] as? Object)?["tools"] as? [Object]
        try check(tools?.contains { $0["name"] as? String == "dashboard" } == true, "未能验证 CoLib 看板连接。")
    }

    func verifyRelease(_ data: Object, installed: String?) throws -> (version: String, digest: String) {
        guard let version = data["version"] as? String, version.matches(#"[0-9]{1,8}\.[0-9]{1,8}\.[0-9]{1,8}"#),
              let zip = data["sha256"] as? String, zip.matches("[a-f0-9]{64}"),
              let setup = data["setup_sha256"] as? String, setup.matches("[a-f0-9]{64}"),
              data["url"] as? String == origin, let text = data["signature"] as? String,
              let signature = Data(base64Encoded: text) else {
            throw SetupError("更新与当前站点不匹配。")
        }
        let canonical = ["CoLib-release-v1", origin, version, zip, setup].joined(separator: "\n")
        let attrs = [kSecAttrKeyType: kSecAttrKeyTypeRSA, kSecAttrKeyClass: kSecAttrKeyClassPublic] as CFDictionary
        guard let key = SecKeyCreateWithData(publicKey as CFData, attrs, nil),
              SecKeyVerifySignature(key, .rsaSignatureMessagePKCS1v15SHA256,
                                    Data(canonical.utf8) as CFData, signature as CFData, nil) else {
            throw SetupError("站点更新签名无效，已停止。")
        }
        for floor in [minimum, installed ?? minimum] {
            try check(version.compare(floor, options: .numeric) != .orderedAscending, "服务端版本较旧，已保留本机组件。")
        }
        return (version, zip)
    }

    func unpack(_ data: Data, version: String, digest: String) throws -> (Object, String) {
        try check(data.digest == digest, "组件校验失败，请重试。")
        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: temporary, withIntermediateDirectories: false,
                                               attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: temporary) }
        let file = temporary.appendingPathComponent("client.zip")
        try data.write(to: file, options: .withoutOverwriting)
        // Read the signed JSON only. No archive paths or installer scripts are executed.
        let extract = Process()
        extract.executableURL = URL(fileURLWithPath: "/usr/bin/unzip")
        extract.arguments = ["-p", file.path, "client.json"]
        extract.environment = ["PATH": "/usr/bin:/bin"]
        let output = Pipe()
        extract.standardOutput = output
        extract.standardError = FileHandle.nullDevice
        try extract.run()
        let bytes = output.fileHandleForReading.readDataToEndOfFile()
        extract.waitUntilExit()
        try check(extract.terminationStatus == 0 && bytes.count <= 8 << 20, "组件内容不完整。")
        let bundle = try bytes.object()
        try check(bundle["url"] as? String == origin && bundle["version"] as? String == version &&
                  bundle["format"] as? Int == 1, "无法识别此版本的组件。")
        return (bundle, bytes.digest)
    }
}
