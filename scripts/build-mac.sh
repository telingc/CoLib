#!/bin/bash
# Apple Silicon build. No private publisher or member credentials on the builder.
set -eu -o pipefail
umask 022
cd "$(dirname "$0")/.."
out="${1:-target/mac-release}"
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/colib.XXXXXXXX")
version=$(tr -d '\r\n ' < src/client/VERSION)
src="$PWD/src/client/macos"
cd "$work"
core=("$src/Release.swift" "$src/Profile.swift" "$src/Install.swift")
compiler=(xcrun swiftc -swift-version 5 -parse-as-library -target arm64-apple-macosx13.0)
# This key only signs the throwaway local test. It cannot sign a production update.
openssl genrsa -out fixture.key 2048 2>/dev/null
fixture=$(openssl rsa -in fixture.key -RSAPublicKey_out -outform DER 2>/dev/null | openssl base64 -A)
python3 - "$version" "$src/../../web/dist/review.html" <<'PY'
import base64, hashlib, json, pathlib, subprocess, sys, zipfile
url = "https://colib.invalid"
v = sys.argv[1]
review = pathlib.Path(sys.argv[2]).read_text(encoding="utf-8")
bundle = dict(url=url, version=v, format=1, logo="svg", antigravity={}, skill={
    "SKILL.md":"hello {{member_id}}", "references/constitution.md":"rules", "assets/review.html":review})
with zipfile.ZipFile("client.zip", "w") as z:
    z.writestr("client.json", json.dumps(bundle))
with open("client.zip","rb") as stream:
    digest = hashlib.sha256(stream.read()).hexdigest()
message = "\n".join(["CoLib-release-v1",url,v,digest,digest]).encode()
signature = subprocess.check_output(["openssl","dgst","-sha256","-sign","fixture.key"], input=message)
with open("fixture.json","w") as out:
    json.dump(dict(version=v,url=url,sha256=digest,setup_sha256=digest,
              signature=base64.b64encode(signature).decode()),out)
PY
"${compiler[@]}" -D SETUP_CHECK "${core[@]}" "$src/Check.swift" -o check
env -u CODEX_HOME ./check "$work" "$fixture" "$version"

if [[ -z "${COLIB_PUBLIC_URL:-}" && -z "${COLIB_PUBLIC_KEY:-}" ]]; then
    export COLIB_PUBLIC_URL="https://colib.invalid" COLIB_PUBLIC_KEY="$fixture"
fi
app=payload/CoLib.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" CoLib.iconset
"${compiler[@]}" -O "${core[@]}" "$src/CoLib.swift" -o "$app/Contents/MacOS/CoLib"
xcrun swift "$src/Icon.swift" "$work/CoLib.iconset"
iconutil -c icns CoLib.iconset -o "$app/Contents/Resources/CoLib.icns"
python3 - "$version" "$app" <<'PY'
import base64, os, pathlib, plistlib, re, sys
v,app = sys.argv[1:]
url,key = os.environ["COLIB_PUBLIC_URL"],os.environ["COLIB_PUBLIC_KEY"]
assert re.fullmatch(r"https://[A-Za-z0-9._-]+(?::[0-9]{1,5})?(?:/[a-zA-Z0-9_./~-]+)?", url) and not url.endswith("/")
assert re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+",v)
der = base64.b64decode(key, validate=True)
assert 265 <= len(der) <= 1024 and der.startswith(b"\x30")
info=dict(CFBundleExecutable="CoLib",CFBundleName="CoLib",CFBundleDisplayName="CoLib",
          CFBundleIconFile="CoLib",CFBundleIdentifier="org.colib.setup",CFBundlePackageType="APPL",
          CFBundleVersion=v,CFBundleShortVersionString=v,CFBundleDevelopmentRegion="zh_CN",
          LSMinimumSystemVersion="13.0",NSHighResolutionCapable=True,CoLibOrigin=url,CoLibKey=key)
pathlib.Path(app,"Contents","Info.plist").write_bytes(plistlib.dumps(info))
PY
codesign --force --sign - "$app"
codesign --verify --strict --verbose=2 "$app"
test "$(lipo -archs "$app/Contents/MacOS/CoLib")" = arm64
pkgbuild --analyze --root payload components.plist
/usr/libexec/PlistBuddy -c 'Set :0:BundleIsRelocatable false' components.plist
pkgbuild --root payload --component-plist components.plist --install-location /Applications \
    --identifier org.colib.setup.pkg --version "$version" CoLib.pkg
mkdir resources
cat > resources/conclusion.html <<'HTML'
<!doctype html><meta charset="utf-8">
<style>body{font:14px -apple-system;line-height:1.65}h2{font-size:19px}</style>
<h2>请在「应用程序」中打开 CoLib</h2>
<p>添加第二台电脑，请选「已有账号」，用已登录的看板授权。</p>
<p>首次加入，请先在默认浏览器打开邀请链接，再选「使用邀请」。</p>
<p>安装完成后重启 Codex 或 Antigravity。</p>
HTML
cat > distribution.xml <<XML
<installer-gui-script minSpecVersion="2">
  <title>CoLib</title>
  <options customize="never" hostArchitectures="arm64" require-scripts="false"/>
  <allowed-os-versions><os-version min="13.0"/></allowed-os-versions>
  <conclusion file="conclusion.html" mime-type="text/html"/>
  <choices-outline><line choice="colib"/></choices-outline>
  <choice id="colib" visible="false"><pkg-ref id="org.colib.setup.pkg"/></choice>
  <pkg-ref id="org.colib.setup.pkg" version="$version">CoLib.pkg</pkg-ref>
</installer-gui-script>
XML
productbuild --distribution distribution.xml --package-path . --resources resources "$out/CoLib-Setup.pkg"
pkgutil --expand-full "$out/CoLib-Setup.pkg" expanded
installed=$(find expanded -type d -name CoLib.app -print -quit)
test -n "$installed"
codesign --verify --strict "$installed"
cmp "$installed/Contents/MacOS/CoLib" "$app/Contents/MacOS/CoLib"
python3 - "$version" "$out" <<'PY'
import os, sys, pathlib, json, hashlib
out = pathlib.Path(sys.argv[2])
digest = hashlib.sha256((out/"CoLib-Setup.pkg").read_bytes()).hexdigest()
key = hashlib.sha256(os.environ["COLIB_PUBLIC_KEY"].encode()).hexdigest()
(out/"mac.json").write_text(json.dumps(dict(version=sys.argv[1],url=os.environ["COLIB_PUBLIC_URL"],
    sha256=digest, key_sha256=key,arch="arm64"))+"\n")
print("Verified Apple Silicon package",sys.argv[1],digest)
PY
