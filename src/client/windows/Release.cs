using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;

// .NET Framework, built with the system C# compiler. The installer trusts a
// single origin and public key compiled by the release operator. No remote
// commands, filenames, launch arguments or redirects are accepted.
internal sealed class Release
{
    internal string VersionText;
    internal string Digest;
    private bool baseline;
    internal static readonly Encoding Utf8 = new UTF8Encoding(false);

    internal static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-", "").ToLowerInvariant(); }
    internal static string Hash(byte[] bytes) { using (var sha = SHA256.Create()) return Hex(sha.ComputeHash(bytes)); }
    internal static string Nonce()
    {
        var bytes = new byte[24];
        using (var rng = RandomNumberGenerator.Create()) rng.GetBytes(bytes);
        return Hex(bytes);
    }
    internal static Dictionary<string, object> Parse(string text)
    {
        return new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(text);
    }
    internal static string ReadField(string file, string name)
    {
        object field;
        return File.Exists(file) && Parse(File.ReadAllText(file)).TryGetValue(name, out field) ? field as string : null;
    }

    static byte[] Fetch(string path, string payload, int limit)
    {
        var request = (HttpWebRequest)WebRequest.Create(Site.Origin + path);
        request.AllowAutoRedirect = false;
        request.Timeout = 15000;
        request.ReadWriteTimeout = 15000;
        request.UserAgent = "CoLib-Setup/1";
        if (payload != null)
        {
            request.Method = "POST";
            request.ContentType = "application/json";
            byte[] data = Utf8.GetBytes(payload);
            request.ContentLength = data.Length;
            using (var stream = request.GetRequestStream()) stream.Write(data, 0, data.Length);
        }
        using (var response = (HttpWebResponse)request.GetResponse())
        {
            if (response.StatusCode == HttpStatusCode.Accepted && payload != null) return null;
            if (response.StatusCode != HttpStatusCode.OK || response.ContentLength > limit)
                throw new InvalidDataException("服务器响应异常，请稍后重试。");
            using (var stream = response.GetResponseStream())
            using (var result = new MemoryStream())
            {
                var buffer = new byte[16384];
                int n;
                while ((n = stream.Read(buffer, 0, buffer.Length)) > 0)
                {
                    if (result.Length + n > limit) throw new InvalidDataException("下载超过大小限制。");
                    result.Write(buffer, 0, n);
                }
                return result.ToArray();
            }
        }
    }

    internal sealed class Pairing
    {
        internal string Member;
        internal bool Replaces;
    }

    internal static string RequestDevice(string challenge)
    {
        var body = new JavaScriptSerializer().Serialize(new {action="register_device",challenge=challenge,platform="Windows"});
        var code = Parse(Utf8.GetString(Fetch("/api/pair", body, 4096)))["code"] as string;
        if (code == null || !Regex.IsMatch(code, @"\A[A-F0-9]{10}\z")) throw new InvalidDataException("配对码无效。");
        return code;
    }

    internal static Pairing Claim(string proof, bool device = false)
    {
        var response = Fetch("/api/pair", new JavaScriptSerializer().Serialize(new {action=device?"check_device":"claim",proof=proof}), 4096);
        if (response == null) return null;
        var data = Parse(Utf8.GetString(response));
        string member = data["member_id"] as string;
        string kind = data["kind"] as string;
        if (member == null || !Regex.IsMatch(member, @"\A[a-z0-9_-]{1,32}\z") ||
            (device ? kind != "device" : (kind != "join" && kind != "replace" && kind != "restore")))
            throw new InvalidDataException("无法确认成员身份。");
        return new Pairing { Member = member, Replaces = kind == "replace" };
    }

    static byte[] ReadPackage(bool demo, string name)
    {
#if SIMULATION
        if (demo)
        {
            using (var input = typeof(Release).Assembly.GetManifestResourceStream("baseline." + name))
            using (var output = new MemoryStream())
            {
                input.CopyTo(output);
                return output.ToArray();
            }
        }
#endif
        return name == "zip" ? Fetch("/install/client.zip", null, 8388608) : Fetch("/install/release.json", null, 8192);
    }

    internal static Release Latest(bool demo)
    {
        var data = Parse(Utf8.GetString(ReadPackage(demo, "json")));
        var version = (string)data["version"];
        var digest = (string)data["sha256"];
        var setup = (string)data["setup_sha256"];
        if ((string)data["url"] != Site.Origin || !Regex.IsMatch(version, @"\A[0-9]{1,8}\.[0-9]{1,8}\.[0-9]{1,8}\z") ||
            !Regex.IsMatch(digest, @"\A[a-f0-9]{64}\z") || !Regex.IsMatch(setup, @"\A[a-f0-9]{64}\z"))
            throw new InvalidDataException("更新信息与本组不匹配。");
        var canonical = String.Join("\n", "CoLib-release-v1", Site.Origin, version, digest, setup);
        var csp = new CspParameters(24) { Flags = CspProviderFlags.CreateEphemeralKey };
        using (var rsa = new RSACryptoServiceProvider(csp))
        {
            rsa.PersistKeyInCsp = false;
            rsa.FromXmlString(Site.PublicKey);
            if (!rsa.VerifyData(Utf8.GetBytes(canonical), "SHA256", Convert.FromBase64String((string)data["signature"])))
                throw new InvalidDataException("更新签名验证失败，已停止。");
        }
        return new Release { VersionText = version, Digest = digest, baseline = demo };
    }

    internal void Extract(string staging)
    {
        byte[] bytes = ReadPackage(baseline, "zip");
        if (Hash(bytes) != Digest) throw new InvalidDataException("安装文件校验未通过，请重新运行。");
        using (var archive = new ZipArchive(new MemoryStream(bytes), ZipArchiveMode.Read))
        {
            foreach (string name in new [] { "client.json", "install.ps1" })
            {
                var entry = archive.GetEntry(name);
                if (entry == null || entry.Length > 8388608) throw new InvalidDataException("安装文件不完整。");
                using (var input = entry.Open())
                using (var file = new FileStream(Path.Combine(staging, name), FileMode.CreateNew, FileAccess.Write, FileShare.None))
                    input.CopyTo(file);
            }
        }
        var bundle = Path.Combine(staging, "client.json");
        if (ReadField(bundle, "url") != Site.Origin || ReadField(bundle, "version") != VersionText)
            throw new InvalidDataException("组件版本或站点不匹配。");
    }
}
