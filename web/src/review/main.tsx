import { useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ArrowDownToLine, Check, CircleHelp, FileText, Laptop, PencilLine } from "lucide-react";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { Button } from "@/components/ui/button";
import { Original } from "./Original";
import {
  doubts,
  draftPattern,
  initialReview,
  maxDraftBytes,
  saveMarkdown,
  sourcePattern,
} from "./local";
import "./review.css";

const initial = initialReview();
const theme = matchMedia("(prefers-color-scheme: dark)");
const applyTheme = () => document.documentElement.classList.toggle("dark", theme.matches);
applyTheme();
theme.addEventListener("change", applyTheme);

function ReviewApp() {
  const [draft, setDraft] = useState(initial.draft);
  const [name, setName] = useState(initial.name);
  const [sources, setSources] = useState(initial.sources);
  const [jump, setJump] = useState({ index: 0 });
  const setCurrent = (index: number) => setJump({ index });
  const [error, setError] = useState(initial.error || "");
  const [message, setMessage] = useState("");
  const [checked, setChecked] = useState(false);
  const [preview, setPreview] = useState(false);
  const [saved, setSaved] = useState(initial.draft);
  const [loading, setLoading] = useState(false);
  const editor = useRef<HTMLTextAreaElement>(null);
  const originalInput = useRef<HTMLInputElement>(null);
  const draftInput = useRef<HTMLInputElement>(null);
  const pending = useMemo(() => doubts(draft), [draft]);
  const dirty = saved !== draft;
  const hasDraft = Boolean(draft.trim());
  const canConfirm = hasDraft && !pending.length && !loading;
  useEffect(
    () => () => {
      for (const item of sources) if (item.uri.startsWith("blob:")) URL.revokeObjectURL(item.uri);
    },
    [sources],
  );
  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = true;
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  function clearStatus() {
    setChecked(false);
    setError("");
    setMessage("");
  }
  async function load(files: File[]) {
    if (!files.length || loading) return;
    const notes = files.filter((f) => draftPattern.test(f.name));
    const pages = files.filter((f) => sourcePattern.test(f.name));
    if (
      notes.length > 1 ||
      pages.length + notes.length !== files.length ||
      (pages.length > 1 && pages.some((f) => /\.pdf$/i.test(f.name)))
    ) {
      setError("请选择一份 Markdown、若干张照片或一份手写 PDF。");
      return;
    }
    const file = notes[0];
    if (file && file.size > maxDraftBytes) {
      setError("转写稿超过 2 MiB，请分篇核对。");
      return;
    }
    if (file && dirty && !window.confirm("替换转写稿会丢失未保存的修改。确定继续吗？")) return;
    try {
      setLoading(true);
      if (file) {
        const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
        setDraft(text);
        setName(file.name);
        setSaved(text);
        setPreview(false);
      }
      if (pages.length) {
        pages.sort((a, b) => a.name.localeCompare(b.name, "zh-CN", { numeric: true }));
        setSources(
          pages.map((page) => ({
            name: page.name,
            uri: URL.createObjectURL(page),
            pdf: /\.pdf$/i.test(page.name) ? page : undefined,
          })),
        );
        setCurrent(0);
      }
      clearStatus();
    } catch {
      setError("读取失败，请选择 UTF-8 编码的 Markdown。");
    } finally {
      setLoading(false);
    }
  }
  function nextDoubt() {
    const pos = editor.current?.selectionEnd || 0;
    const match = pending.find((d) => d.start >= pos) ?? pending[0];
    if (!match) return;
    if (match.page != null && (sources[match.page] || sources[0]?.pdf)) setCurrent(match.page);
    setPreview(false);
    requestAnimationFrame(() => {
      const control = editor.current;
      if (!control) return;
      control.focus();
      control.setSelectionRange(match.start, match.start + match.label.length);
      // Chrome scrolls to an offscreen selection on refocus.
      control.blur();
      control.focus();
    });
  }
  function save(verified: boolean) {
    if (!hasDraft || loading || (verified && (!canConfirm || !checked))) return;
    saveMarkdown(draft, name, verified);
    setSaved(draft);
    setMessage(
      verified
        ? "请在下载目录确认已核稿，交给 Agent 后再决定是否发布。"
        : "已请求保存草稿，核对后再发布。",
    );
  }
  return (
    <main
      className="review-page"
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("Files")) e.preventDefault();
      }}
      onDrop={(e) => {
        if (!e.dataTransfer.types.includes("Files")) return;
        e.preventDefault();
        void load(Array.from(e.dataTransfer.files));
      }}
    >
      <header className="flex items-center justify-between gap-2">
        <h1 className="flex items-center gap-2 text-lg font-semibold tracking-tight">
          <PencilLine className="size-5" />
          手写核对
        </h1>
        <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <Laptop className="size-4" />
          仅在本机处理
        </span>
      </header>
      <input
        hidden
        type="file"
        ref={originalInput}
        multiple
        aria-label="原件文件"
        accept=".png,.jpg,.jpeg,.webp,.pdf"
        onChange={(e) => {
          void load(Array.from(e.target.files || []));
          e.target.value = "";
        }}
      />
      <input
        hidden
        type="file"
        ref={draftInput}
        aria-label="转写文件"
        accept=".md,.markdown,.txt"
        onChange={(e) => {
          void load(Array.from(e.target.files || []));
          e.target.value = "";
        }}
      />
      <div className="review-columns">
        <Original
          sources={sources}
          jump={jump}
          select={setCurrent}
          pick={() => originalInput.current?.click()}
        />
        <section aria-label="转写稿" className="review-sheet">
          <div className="review-tools">
            <Button
              variant="ghost"
              size="sm"
              title={name}
              onClick={() => draftInput.current?.click()}
              className="min-w-0 shrink px-1.5"
            >
              <FileText className="shrink-0" />
              <span className="truncate">{hasDraft ? name : "导入转写稿"}</span>
            </Button>
            <div className="ml-auto flex shrink-0 rounded-lg bg-muted p-0.5">
              {["编辑", "预览"].map((item, n) => (
                <Button
                  key={item}
                  aria-pressed={preview === Boolean(n)}
                  size="xs"
                  variant="ghost"
                  className="aria-pressed:bg-background aria-pressed:shadow-xs"
                  onClick={() => setPreview(Boolean(n))}
                >
                  {item}
                </Button>
              ))}
            </div>
          </div>
          <textarea
            hidden={preview}
            ref={editor}
            aria-label="编辑转写稿"
            spellCheck={false}
            readOnly={loading}
            className="min-h-0 w-full flex-1 resize-none px-5 py-4 font-mono text-sm leading-7 focus-visible:outline-none"
            placeholder="粘贴或拖入 Agent 写好的 Markdown 转写稿。&#10;&#10;把模糊的位置写成 ⟦待核：第 1 页，正负号⟧，就能逐项定位。"
            value={draft}
            onChange={(e) => {
              clearStatus();
              setDraft(e.target.value);
            }}
          />
          {preview && (
            <div
              tabIndex={0}
              aria-label="排版预览"
              className="min-h-0 flex-1 overflow-auto px-5 py-4 break-words"
            >
              {hasDraft ? (
                <MarkdownRenderer markdown={draft} omitImages textOnlyLinks />
              ) : (
                <p className="text-sm text-muted-foreground">导入或粘贴转写稿后可预览公式。</p>
              )}
            </div>
          )}
          <div className="flex flex-wrap items-center justify-between gap-1 border-t px-3 py-1.5">
            {pending.length ? (
              <Button
                variant="ghost"
                size="sm"
                className="gap-1.5 text-amber-800 dark:text-amber-300"
                onClick={nextDoubt}
              >
                <CircleHelp />
                待核 {pending.length} 处 · 下一处
              </Button>
            ) : (
              <label className="flex items-center gap-2 px-1 text-sm">
                <input
                  type="checkbox"
                  className="size-4 accent-foreground"
                  disabled={!canConfirm}
                  checked={checked}
                  onChange={(e) => setChecked(e.target.checked)}
                />
                我已逐页核对
              </label>
            )}
            <Button
              variant="ghost"
              size="sm"
              disabled={!hasDraft || loading}
              onClick={() => save(false)}
            >
              另存草稿
            </Button>
          </div>
        </section>
      </div>
      <footer className="flex items-center justify-between gap-2">
        <p
          className={
            "text-xs leading-relaxed " + (error ? "text-destructive" : "text-muted-foreground")
          }
          role="status"
          aria-live="polite"
        >
          {error ||
            message ||
            (pending.length
              ? "点击待核提示可选中原文。请对照原件补全，再保存已核稿。"
              : "请留意负号、上下标和积分限。保存只会下载 Markdown。")}
        </p>
        <Button size="sm" disabled={!checked || !canConfirm} onClick={() => save(true)}>
          {checked ? <Check /> : <ArrowDownToLine />}保存已核稿
        </Button>
      </footer>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<ReviewApp />);
