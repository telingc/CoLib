"""Prepare a private, offline side-by-side review of an agent's transcription.

Use only explicitly selected local notes. Does not perform OCR, upload, or write
to the notes directory. The HTML contains the draft and references to originals.
"""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile


MARKER = "__COLIB_REVIEW__"
LIMIT = 2 << 20
PHOTOS = {".png", ".jpg", ".jpeg", ".webp"}


def local_path(path):
    if str(path).startswith(("//", "\\\\")):
        raise ValueError("请选择本机文件。")
    result = path.expanduser().resolve()
    if not result.as_uri().startswith("file:///"):
        raise ValueError("请选择本机文件。")
    return result


def document(path, extensions):
    file = local_path(path)
    if file.suffix.casefold() not in extensions or not file.is_file():
        raise ValueError("请选择本机的 Markdown 转写稿及 PNG、JPEG、WebP 或 PDF 原件。")
    return file


def prepare(draft, originals, state):
    draft = document(draft, {".md", ".markdown", ".txt"})
    sources = [document(p, PHOTOS | {".pdf"}) for p in originals]
    if len(sources) > 1 and any(p.suffix.casefold() == ".pdf" for p in sources):
        raise ValueError("一次核对一份手写 PDF 或一组按页排列的图片。")
    with draft.open("rb") as handle:
        raw = handle.read(LIMIT + 1)
    if len(raw) > LIMIT or not raw.strip():
        raise ValueError("请提供非空且不超过 2 MiB 的转写稿。")
    try:
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        raise ValueError("转写稿需要使用 UTF-8 编码。") from None

    here = Path(__file__).resolve().parent
    template = here.parent / "assets" / "review.html"
    if not template.exists() and here.name == "client" and here.parent.name == "src":
        template = here.parent.parent / "web" / "dist" / "review.html"
    html = template.read_text(encoding="utf-8")
    if html.count(MARKER) != 1:
        raise ValueError("核对模板版本不匹配，请更新 CoLib。")
    # Never interpolate unescaped filenames, markup or Markdown into HTML.
    data = json.dumps({"name": draft.name, "draft": text, "sources": [p.as_uri() for p in sources]},
                      ensure_ascii=False).encode("utf-8")
    payload = html.replace(MARKER, base64.b64encode(data).decode("ascii"))
    state = local_path(state)
    folder = state / "reviews"
    if local_path(folder) != folder:
        raise ValueError("核对目录不能指向其他位置。")
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    key = hashlib.sha256(data).hexdigest()[:24]
    output = folder / (key + ".html")
    pending = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=folder, delete=False) as handle:
            pending = Path(handle.name)
            handle.write(payload)
        os.replace(pending, output)
    finally:
        if pending is not None:
            pending.unlink(missing_ok=True)
    return output


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--draft", type=Path, required=True, help="Agent-written UTF-8 Markdown draft")
    args.add_argument("--source", type=Path, action="append", required=True,
                      help="One handwritten PDF, or repeat in page order for photos")
    args.add_argument("--state-dir", type=Path, default=Path.home() / ".colib")
    opts = args.parse_args()
    result = prepare(opts.draft, opts.source, opts.state_dir)
    print(json.dumps({"review": str(result), "private": True, "uploaded": False}))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        sys.exit(str(error) if type(error) is ValueError else "无法生成本机核对页，请检查文件和目录权限。")
