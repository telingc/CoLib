"""Offline-capable, dependency-free CoLib setup for macOS and Linux."""
import argparse
import datetime
import getpass
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
from urllib import request
from urllib.error import HTTPError
from urllib.parse import urlsplit

PLATFORM = "macOS" if sys.platform == "darwin" else "Windows" if os.name == "nt" else "Linux"


def encode(data):
    return json.dumps(data, ensure_ascii=False, indent=2) + "\n"


def companion(base, state):
    return {"command": sys.executable,
            "args": ["-I", "-B", str(base / "skills/colib-librarian/scripts/workbench.py"),
                     "stdio", "--board", "--state-dir", str(state)]}


def add_companion(current, base, state):
    # Pair only the exact registration managed by this installer. Leave
    # custom commands and explicit tool policies on their existing transport.
    spec = companion(base, state)
    eol = "\r\n" if "\r\n" in current else "\n"
    block = eol.join((
        "[mcp_servers.colib_local]", "command = " + json.dumps(spec["command"], ensure_ascii=False),
        "args = " + json.dumps(spec["args"], ensure_ascii=False), "tool_timeout_sec = 100"))
    old = block.replace('"--board", ', '')
    restricted = re.search(r"""(?ms)^\s*\[\s*mcp_servers\s*\.\s*["']?colib(?:_local)?["']?\s*\][^\[]*?(?:(?:disabled|enabled)_tools\s*=|enabled\s*=\s*false)""", current)
    if restricted:
        return current.replace(block, old, 1), False
    if "colib_local" not in current:
        return current.rstrip() + eol + eol + block + eol, True
    if current.count("[mcp_servers.colib_local]") != 1 or not (old in current or block in current):
        return current, False
    return current.replace(old, block, 1), True


def merge_toml(current, url, token, version, paired=False):
    # Ignore table-like lines inside developer_instructions and other TOML strings.
    # Keep the original lines (including comments and user tool restrictions).
    strings = re.compile(r'''"{3}.*?(?<!\\)"{3,5}|'{3}.*?'{3,5}|"(?:\\.|[^"\\\n])*"|'[^'\n]*'|#[^\n]*''', re.S)

    def mask(match):
        text = match.group()
        return re.sub(r"[^\r\n]", " ", text) if "\n" in text else text

    source = strings.sub(mask, current)
    if re.search(r"""(?m)^[ \t]*mcp_servers\s*(?:=|\.\s*["']?colib["']?\s*[.=])""", source) or re.search(
        r"""(?ms)^\s*\[mcp_servers\][^\[]*?^\s*["']?colib["']?\s*=""", source
    ):
        raise ValueError("检测到内联 CoLib 表，不能安全更新连接。原配置保持不变。")
    table = re.compile(
        r"""^\s*\[\s*["']?mcp_servers["']?\s*\.\s*["']?colib["']?(\s*\.\s*["']?http_headers["']?)?\s*\]\s*(?:#.*)?$"""
    )
    eol = "\r\n" if "\r\n" in current else "\n"
    endpoint = f'url = "{url}/mcp"'
    header = eol.join((f'Authorization = "Bearer {token}"', 'X-CoLib-Client = "Codex"',
                       f'X-CoLib-Version = "{version}"', f'X-CoLib-Platform = "{PLATFORM}"'))
    if paired:
        header += eol + 'X-CoLib-Board = "local"'
    output = []
    section = ""
    seen = set()
    for line, visible in zip(re.split(r"(?<=\n)", current), re.split(r"(?<=\n)", source)):
        if visible.lstrip().startswith("["):
            entry = table.match(visible)
            section = ""
            if entry:
                section = "headers" if entry[1] else "server"
                if section in seen:
                    raise ValueError("检测到重复的 CoLib 表，请先确认保留哪一个。")
                seen.add(section)
                output.extend([line.rstrip("\r\n"), eol, header if entry[1] else endpoint, eol])
                continue
        if section == "server":
            if re.match(r"""^\s*["']?(?:url|bearer_token_env_var)["']?\s*=""", visible):
                continue
            if re.match(r"""^\s*["']?(?:command|args|http_headers|env_http_headers)["']?\s*[.=]""", visible):
                raise ValueError("检测到自定义 CoLib 传输配置，未覆盖原来的连接。")
        if section == "headers" and re.match(r"""^\s*["']?(?:Authorization|X-CoLib-Client|X-CoLib-Version|X-CoLib-Platform|X-CoLib-Board)["']?\s*=""", visible, re.I):
            continue
        output.append(line)

    result = "".join(output)
    if "server" not in seen:
        result = (result.rstrip() + 2 * eol if result.strip() else "") + eol.join((
            "[mcp_servers.colib]", endpoint, "startup_timeout_sec = 10", "tool_timeout_sec = 30", "",
        ))
    if "headers" not in seen:
        result = result.rstrip() + eol + "[mcp_servers.colib.http_headers]" + eol + header + eol
    if sys.version_info >= (3, 11):
        import tomllib
        tomllib.loads(result)
    return result


class NoRedirect(request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def check_connection(url, token):
    data = b'{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
    headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
    try:
        req = request.Request(url + "/mcp", data=data, headers=headers)
        with request.build_opener(NoRedirect).open(req, timeout=10) as res:
            names = {item["name"] for item in json.load(res)["result"]["tools"]}
        if "dashboard" not in names:
            raise ValueError()
    except Exception:
        raise ValueError("无法验证服务器或成员连接。仅离线安装可追加 --offline。") from None
    if "app_bounty" not in names:
        print("服务器尚未启用多人接榜，请管理员升级服务端。")
    print("已验证 CoLib 服务和成员连接。")


def link_device(url):
    if not url.startswith("https://") and urlsplit(url).hostname not in ("127.0.0.1", "::1", "localhost"):
        raise ValueError("仅支持 HTTPS 或本机测试。")
    def send(**fields):
        req = request.Request(url + "/api/pair", data=encode(fields).encode(),
                              headers={"Content-Type": "application/json"})
        with request.build_opener(NoRedirect).open(req, timeout=12) as res:
            return json.load(res)

    proof = secrets.token_hex(24)
    challenge = hashlib.sha256(("device:" + proof).encode()).hexdigest()
    code = send(action="register_device", challenge=challenge, platform=PLATFORM)["code"]
    if not re.fullmatch("[A-F0-9]{10}", code):
        raise ValueError("配对码无效。")
    print("在自己已登录的看板打开「我的设备 → 添加设备」，输入", code[:5], code[5:], "（5 分钟内有效）", flush=True)
    deadline = time.monotonic() + 300
    while time.monotonic() < deadline:
        time.sleep(2)
        reply = send(action="check_device", proof=proof)
        if reply.get("pending"):
            continue
        member = reply.get("member_id", "")
        if reply.get("kind") != "device" or not re.fullmatch("[a-z0-9_-]{1,32}", member):
            raise ValueError("配对结果无效。")
        if input(f"确认连接本人的 @{member} 账号？[y/N] ").strip().lower() != "y":
            raise ValueError("已取消。")
        return f"cld_{member}_{proof}"
    raise ValueError("配对超时，请重新运行。")


def exchange(url, code, member, token=None):
    payload = {"invite": code}
    if token:
        payload["token_hash"] = hashlib.sha256(token.encode()).hexdigest()
    try:
        req = request.Request(url + "/api/join", data=encode(payload).encode(),
                              headers={"Content-Type": "application/json"})
        with request.build_opener(NoRedirect).open(req, timeout=12) as res:
            result = json.load(res)
        if result.get("member_id") != member or result.get("activated") is not bool(token):
            raise ValueError()
    except HTTPError as exc:
        if exc.code == 410:
            raise ValueError("邀请已过期、失效或已使用。请打开新的邀请链接。") from None
        raise ValueError("无法验证邀请。请检查服务器地址和版本。") from None
    except Exception:
        raise ValueError("无法确认邀请，请检查网络并在本机重新运行安装器。") from None


def read_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        raise ValueError(f"无法读取 {path}。请检查编码与格式。") from None


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--client", choices=("auto", "codex", "antigravity", "both"), default="auto")
    ap.add_argument("--codex-mode", choices=("auto", "plugin", "skill"), default="auto")
    ap.add_argument("--home-dir", type=Path)
    ap.add_argument("--credentials", type=Path)
    ap.add_argument("--add-device", action="store_true", help="使用已登录设备授权本机")
    ap.add_argument("--offline", action="store_true")
    ap.add_argument("--check-only", action="store_true")
    args = ap.parse_args()
    os.umask(0o077)
    root = Path(__file__).resolve().parent
    home = (args.home_dir or Path.home()).resolve()
    state = home / ".colib"
    codex_root = home / ".codex"
    if not args.home_dir and os.environ.get("CODEX_HOME"):
        codex_root = Path(os.environ["CODEX_HOME"]).resolve()
    gemini = home / ".gemini"
    digest = "__BUNDLE_HASH__"
    path = root / "client.json"
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError("安装包内容不完整或版本混用，请重新解压。")
    bundle = read_json(path)
    if bundle.get("format") != 1:
        raise ValueError("不支持此版本的安装包。")
    existing = state / "credentials.json"
    source = args.credentials or next((p for p in (existing, root / "credentials.json") if p.is_file()), None)
    had_private = existing.is_file()
    code = None
    invite_file = root / "invitation.txt"
    invitation = invite_file.read_text("utf-8-sig").strip() if invite_file.is_file() else ""
    if args.add_device:
        if invitation or args.credentials or args.offline or args.check_only or (root / "credentials.json").exists():
            raise ValueError("添加设备请使用通用在线安装包，勿同时传入邀请或凭据。")
        invitation = link_device(bundle["url"])
    if source:
        creds = read_json(source)
        url = creds["url"].rstrip("/")
        member, token = creds["member_id"], creds["token"]
        if invitation and (bundle["url"] != url or not re.fullmatch("cl[jd]_" + re.escape(member) + "_[0-9a-f]{48}", invitation)):
            raise ValueError("本机已连接其他账号或小组。请使用通用更新包，原配置未改动。")
        if invitation and had_private and (source != existing or existing.is_symlink()):
            raise ValueError("私人邀请不能与其他凭据同时安装。")
        if invitation and creds.get("joined_with") != hashlib.sha256(invitation.encode()).hexdigest():
            source = None
    if not source:
        url = bundle["url"]
        print("首次接入", url)
        secret = invitation or getpass.getpass("粘贴私人邀请链接或已有 Token（输入隐藏）").strip()
        secret = secret.removeprefix(url + "/join#")
        match = re.fullmatch(r"cl[jd]_([a-z0-9_-]{1,32})_[0-9a-f]{48}", secret)
        if match:
            if args.offline:
                raise ValueError("首次激活邀请必须联网。")
            member, code = match.group(1), secret
            pending = state / ("join-" + hashlib.sha256(code.encode()).hexdigest()[:24] + ".json")
            if pending.is_symlink():
                raise ValueError("临时凭据不能是符号链接。")
            if pending.is_file():
                staged = read_json(pending)
                if staged["url"] != url or staged["member_id"] != member:
                    raise ValueError("待激活账号与本机不匹配。")
                token = staged["token"]
            else:
                token = f"clb_{member}_{secrets.token_hex(20)}"
        else:
            token = secret
            match = re.fullmatch(r"clb_([a-z0-9_-]{1,32})_[0-9a-f]{40}", token)
            if not match:
                raise ValueError("请使用本组的完整邀请链接或本人 Token。")
            member = match.group(1)
    if not re.fullmatch("[a-z0-9_-]{1,32}", member) or not re.fullmatch("clb_" + re.escape(member) + "_[0-9a-f]{40}", token):
        raise ValueError("成员标识与 Token 不匹配，请使用本人的 credentials.json。")
    if not re.fullmatch(r"https?://([a-zA-Z0-9_.-]+|\[[0-9a-fA-F:]+\])(:\d{1,5})?(/[a-zA-Z0-9_./~-]*)?", url) or (
        url.startswith("http:") and urlsplit(url).hostname not in ("localhost", "127.0.0.1", "::1")
    ):
        raise ValueError("请使用 HTTPS 或环回地址。")
    if not args.offline and not code:
        check_connection(url, token)
    cli = shutil.which("codex")
    use_codex = args.client in ("codex", "both") or (args.client == "auto" and (cli or codex_root.is_dir()))
    use_gemini = args.client in ("antigravity", "both") or (args.client == "auto" and gemini.is_dir())
    if not use_codex and not use_gemini:
        raise ValueError("未检测到客户端，指定 --client codex 或 --client antigravity。")
    mode = args.codex_mode
    print(f"CoLib {bundle['version']}  @{member}  {url}")
    if use_codex:
        config = codex_root / "config.toml"
        toml = config.read_bytes().decode("utf-8-sig") if config.exists() else ""
        plugin = "colib@colib-team" in toml
        skill = (codex_root / "skills/colib-librarian/SKILL.md").is_file()
        if mode == "auto":
            mode = "plugin" if plugin or (cli and not skill) else "skill"
        if mode == "plugin" and (not cli or skill):
            raise ValueError("未找到 Codex CLI 或已有独立 Skill，使用 --codex-mode skill 避免重复安装。")
        if mode == "skill" and plugin:
            raise ValueError("已安装 Codex 插件，请使用插件模式更新。")
        skill_base = codex_root if mode == "skill" else state / "marketplace/plugins/colib"
        config_text, paired = add_companion(toml, skill_base, state)
        merged = merge_toml(config_text, url, token, bundle["version"], paired)
        print("Codex ·", mode)
    if use_gemini:
        print("Antigravity · plugin")
    if args.check_only:
        if code:
            exchange(url, code, member)
            print("邀请有效，尚未激活。")
        print("检查完成，未写入文件。")
        return

    if code:
        # Stage a locally generated secret before the one-time request. If a
        # reply is lost, a retry can recover by verifying this same credential.
        retry = pending.is_file()
        if not retry:
            exchange(url, code, member)
            state.mkdir(parents=True, exist_ok=True)
            with pending.open("x", encoding="utf-8") as out:
                out.write(encode({"member_id": member, "url": url, "token": token,
                                  "joined_with": hashlib.sha256(code.encode()).hexdigest()}))
        verified = False
        try:
            exchange(url, code, member, token)
        except ValueError:
            if not retry:
                raise
            check_connection(url, token)
            verified = True
        if (existing.is_symlink() or had_private != existing.exists()
                or had_private and read_json(existing)["token"] != creds["token"]):
            raise ValueError("账号在安装期间发生变化，已保留待恢复凭据。")
        os.replace(pending, existing)
        source = existing
        print("已激活本机账号。若后续插件安装中断，直接重试即可。")
        if not verified:
            check_connection(url, token)

    archive = state / "backups" / datetime.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    changes = {}

    def write(base, scope, rel, content):
        rel = Path(rel)
        if rel.is_absolute() or ".." in rel.parts:
            raise ValueError("无效的安装路径。")
        dest = base / rel
        if dest.is_symlink():
            raise ValueError(f"请确认链接指向的配置文件 {dest}。")
        backup = None
        if dest.exists():
            if dest.read_bytes() == content.encode("utf-8"):
                return
            backup = archive / scope / rel
            backup.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(dest, backup)
        dest.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=dest.parent, mode="w", encoding="utf-8", newline="", delete=False) as tmp:
            tmp.write(content)
        try:
            os.replace(tmp.name, dest)
            changes[dest] = backup
        finally:
            Path(tmp.name).unlink(missing_ok=True)

    def install_skill(base, scope):
        for rel, text in bundle["skill"].items():
            write(base, scope, "skills/colib-librarian/" + rel, text.replace("{{member_id}}", member))

    def codex(*command):
        env = dict(os.environ, CODEX_HOME=str(codex_root), HOME=str(home), USERPROFILE=str(home))
        result = subprocess.run([cli, "plugin", *command, "--json"], cwd=state, env=env, capture_output=True, timeout=60)
        if result.returncode:
            raise ValueError("Codex 未能安装本地插件。可使用 --codex-mode skill 安装独立 Skill。")
        return json.loads(result.stdout)

    try:
        if source != existing:
            write(state, "state", "credentials.json", encode({"member_id": member, "url": url, "token": token}))
        if use_gemini:
            base = gemini / "config/plugins/colib"
            auth = {"url": url + "/mcp", "headers": {"Authorization": "Bearer " + token,
                    "X-CoLib-Board": "local", "X-CoLib-Client": "Antigravity", "X-CoLib-Platform": PLATFORM, "X-CoLib-Version": bundle["version"]}}
            write(base, "antigravity", "plugin.json", encode(bundle["antigravity"]))
            write(base, "antigravity", "assets/logo.svg", bundle["logo"])
            write(base, "antigravity", "rules/AGENTS.md", bundle["skill"]["references/constitution.md"])
            write(base, "antigravity", "mcp_config.json", encode({"mcpServers": {
                "colib": auth, "colib_local": companion(base, state)}}))
            install_skill(base, "antigravity")
        if use_codex:
            write(codex_root, "codex", "config.toml", merged)
            if mode == "skill":
                install_skill(codex_root, "codex")
            else:
                market = state / "marketplace"
                base = market / "plugins/colib"
                write(market, "catalog", ".agents/plugins/marketplace.json", encode(bundle["catalog"]))
                write(base, "plugin", "plugin.json", encode(bundle["codex"]))
                write(base, "plugin", "assets/logo.svg", bundle["logo"])
                install_skill(base, "plugin")
                if codex("marketplace", "add", "./marketplace")["marketplaceName"] != "colib-team":
                    raise ValueError("本地插件目录未生效。")
                if codex("add", "colib@colib-team")["pluginId"] != "colib@colib-team":
                    raise ValueError("未收到 Codex 插件安装回执。")
        target = "Both" if use_gemini and use_codex else "Codex" if use_codex else "Antigravity"
        write(state, "state", "installation.json", encode({"version": bundle["version"], "bundle": digest,
              "member_id": member, "client": target, "codex_mode": mode.title()}))
    except Exception:
        for dest, backup in reversed(list(changes.items())):
            if backup:
                shutil.copyfile(backup, dest)
            else:
                dest.unlink(missing_ok=True)
        raise
    if archive.is_dir():
        print(f"旧文件仅在本机备份至 {archive}")
    print("安装完成。重启已打开的客户端，在新对话中说「打开 CoLib 看板」。")


if __name__ == "__main__":
    try:
        main()
    except (KeyboardInterrupt, EOFError):
        sys.exit("已取消。")
    except Exception as exc:
        sys.exit(f"CoLib 安装未完成。{exc}")
