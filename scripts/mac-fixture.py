"""Create and verify a short-lived test release for the native Mac client.

This fixture only targets colib.invalid. Production signing keys, installers,
member credentials and user profiles are never accessed.
"""
import argparse
import base64
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
ORIGIN = "https://colib.invalid"


def assemble(version):
    skill = {
        "SKILL.md": "hello {{member_id}}",
        "references/constitution.md": "rules",
    }
    inputs = {
        "references/handwriting.md": "src/prompts/skill/handwriting.md",
        "assets/review.html": "web/dist/review.html",
        "assets/colib.svg": "web/src/colib.svg",
        "assets/colib-dark.svg": "web/src/colib-dark.svg",
        "scripts/review.py": "src/client/review.py",
        "scripts/inspect-notes.py": "src/client/inspect_notes.py",
        "scripts/workbench.py": "src/client/workbench.py",
        "assets/workbench.gz.b64": "web/dist/workbench.gz.b64",
    }
    for key, path in inputs.items():
        skill[key] = (ROOT / path).read_text(encoding="utf-8")
    if "__COLIB_REVIEW__" not in skill["assets/review.html"]:
        raise ValueError("Rebuild web/dist/review.html before packaging")
    bundle = dict(url=ORIGIN, version=version, format=1, logo="svg", antigravity={}, skill=skill)
    payload = json.dumps(bundle, ensure_ascii=False).encode("utf-8")
    buf = BytesIO()
    with ZipFile(buf, "w", ZIP_DEFLATED) as z:
        z.writestr("client.json", payload)
    data = buf.getvalue()
    if max(len(data), len(payload)) > 8 << 20:
        raise ValueError("Fixture exceeds the native updater's 8 MiB limit")
    with ZipFile(buf) as z:
        if json.loads(z.read("client.json")) != bundle:
            raise ValueError("Fixture round trip failed")
    return data


def seal(version, data):
    digest = sha256(data).hexdigest()
    message = "\n".join(["CoLib-release-v1", ORIGIN, version, digest, digest]).encode()
    with TemporaryDirectory(prefix="colib-fixture-") as temp:
        def openssl(*args, stdin=None):
            return subprocess.check_output(["openssl", *args], cwd=temp, input=stdin, timeout=30)

        openssl("genrsa", "-out", "test.key", "2048")
        public = openssl("rsa", "-in", "test.key", "-RSAPublicKey_out", "-outform", "DER")
        openssl("rsa", "-in", "test.key", "-pubout", "-out", "test.pub")
        signature = openssl("dgst", "-sha256", "-sign", "test.key", stdin=message)
        (Path(temp) / "test.sig").write_bytes(signature)
        openssl("dgst", "-sha256", "-verify", "test.pub", "-signature", "test.sig", stdin=message)
    manifest = dict(version=version, url=ORIGIN, sha256=digest, setup_sha256=digest,
                    signature=base64.b64encode(signature).decode("ascii"))
    return base64.b64encode(public).decode("ascii"), manifest


def write_files(folder, data, manifest):
    with (folder / "client.zip").open("xb") as out:
        out.write(data)
    with (folder / "fixture.json").open("x", encoding="utf-8") as out:
        json.dump(manifest, out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write", type=Path, metavar="NEW_WORK_DIR")
    args = parser.parse_args()
    version = (ROOT / "src/client/VERSION").read_text(encoding="utf-8").strip()
    data = assemble(version)
    public, manifest = seal(version, data)
    if args.check:
        with TemporaryDirectory(prefix="colib-mac-") as temp:
            folder = Path(temp)
            write_files(folder, data, manifest)
            stored = json.loads((folder / "fixture.json").read_text(encoding="utf-8"))
            if sha256((folder / "client.zip").read_bytes()).hexdigest() != stored["sha256"]:
                raise ValueError("Test release digest mismatch")
        print(f"Verified Mac fixture {version}: client.zip, {len(data)} bytes, signature and review assets")
    else:
        write_files(args.write, data, manifest)
        print(public)


if __name__ == "__main__":
    main()
