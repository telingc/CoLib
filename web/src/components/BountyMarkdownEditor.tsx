import { useId, useLayoutEffect, useRef, useState } from "react";
import { FileUp, PenLine, Eye } from "lucide-react";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { Button } from "@/components/ui/button";

const MAX_BYTES = 64 * 1024;
export function bodyError(text: string, label = "题面") {
  if (text.includes("\0")) return label + "不能包含二进制数据。";
  if (new TextEncoder().encode(text).length > MAX_BYTES)
    return label + "超过 64 KiB，请精简后再提交。";
  return "";
}

interface EditorProps {
  value: string;
  onChange: (markdown: string, heading?: string) => void;
  disabled: boolean;
  editing?: boolean;
  useHeading?: boolean;
  answer?: boolean;
}

// Files stay in memory until the member explicitly publishes or saves.
export function BountyMarkdownEditor({
  value,
  onChange,
  disabled,
  editing,
  useHeading,
  answer = false,
}: EditorProps) {
  const label = answer ? "方案" : "题面";
  const input = useRef<HTMLInputElement>(null);
  const id = useId();
  const [dragging, setDragging] = useState(false);
  const [showPreview, setPreview] = useState(false);
  const preview = showPreview && !!value.trim();
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const readSequence = useRef(0);
  useLayoutEffect(() => {
    readSequence.current++;
    if (!value) setPreview(false);
  }, [value, disabled, useHeading]);
  const invalid = bodyError(value, label);

  async function load(file: File) {
    const sequence = ++readSequence.current;
    setError("");
    setNotice("");
    try {
      if (!/\.(md|markdown)$/i.test(file.name) || file.size > MAX_BYTES)
        throw new Error("请选择不超过 64 KiB 的 .md 或 .markdown 文件。");
      const source = new TextDecoder("utf-8", { fatal: true })
        .decode(await file.arrayBuffer())
        .replace(/\r\n?/g, "\n");
      if (!input.current || sequence !== readSequence.current) return;
      const problem = bodyError(source, label);
      if (problem) throw new Error(problem);
      const text = source.replace(/^---[ \t]*\n[\s\S]*?\n(?:---|\.\.\.)[ \t]*(?:\n|$)/, "");
      if (!text.trim()) throw new Error("文件中没有可导入的" + label + "。");
      const heading = useHeading && !value.trim() && text.match(/^\s*#\s+([^\n]+)(?:\n|$)/);
      const body = heading ? text.slice(heading[0].length).replace(/^\n+/, "") : text;
      const merged = value.trim() ? value.trimEnd() + "\n\n" + body : body;
      const overflow = bodyError(merged, label);
      if (overflow) throw new Error(overflow);
      onChange(merged, heading ? heading[1].trim() : undefined);
      setNotice(
        (text !== source ? "已略过文件头元数据。" : "") + "内容仅在本机预览，提交前请检查。",
      );
      setPreview(false);
    } catch (reason) {
      if (!input.current || sequence !== readSequence.current) return;
      setError(
        reason instanceof TypeError
          ? "无法读取，请确认文件采用 UTF-8 编码。"
          : reason instanceof Error
            ? reason.message
            : "读取失败，请重新选择文件。",
      );
    }
  }
  return (
    <div
      className={"space-y-1.5 rounded-lg " + (dragging ? "ring-2 ring-primary/35" : "")}
      onDragOver={(event) => {
        if (!event.dataTransfer.types.includes("Files")) return;
        event.preventDefault();
        if (!disabled) setDragging(true);
      }}
      onDragLeave={(event) => {
        if (
          !(event.relatedTarget instanceof Node) ||
          !event.currentTarget.contains(event.relatedTarget)
        )
          setDragging(false);
      }}
      onDrop={(event) => {
        if (!event.dataTransfer.types.includes("Files")) return;
        event.preventDefault();
        setDragging(false);
        if (disabled) return;
        if (event.dataTransfer.files.length !== 1) {
          setError("每次拖入一个 Markdown 文件。");
          return;
        }
        void load(event.dataTransfer.files[0]);
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-1">
        <div className="flex items-center gap-1">
          <label htmlFor={id} className="text-xs font-medium">
            {label}
          </label>
          <Button
            type="button"
            variant="ghost"
            size="xs"
            disabled={disabled || (!preview && (!value.trim() || !!invalid))}
            onClick={() => setPreview(!preview)}
          >
            {preview ? <PenLine /> : <Eye />}
            {preview ? "返回编辑" : "预览" + label}
          </Button>
        </div>
        <input
          ref={input}
          type="file"
          className="hidden"
          disabled={disabled}
          aria-label="选择 Markdown 文件"
          accept=".md,.markdown"
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (file) void load(file);
          }}
        />
        <Button
          type="button"
          size="xs"
          variant="ghost"
          className="text-muted-foreground"
          disabled={disabled}
          onClick={() => input.current?.click()}
        >
          <FileUp />
          {value.trim() ? "追加 Markdown" : "导入 Markdown"}
        </Button>
      </div>
      {preview ? (
        <div
          className="reading-body max-h-[40dvh] overflow-auto rounded-lg border bg-background p-3"
          aria-label={label + "预览"}
        >
          <MarkdownRenderer markdown={value} textOnlyLinks omitImages />
        </div>
      ) : (
        <textarea
          id={id}
          aria-label={editing ? "修改已有题面" : "Markdown " + label}
          className="reading-body block min-h-16 w-full resize-y rounded-lg border bg-background p-3 text-sm leading-relaxed"
          rows={editing ? 9 : Math.min(9, Math.max(answer ? 5 : 2, value.split("\n").length))}
          disabled={disabled}
          value={value}
          placeholder={
            answer
              ? "写下思路和推导，或拖入 Markdown。支持公式和 [[笔记链接]]。"
              : "写下背景和解答要求，或拖入 Markdown。支持公式和 [[笔记链接]]。"
          }
          onChange={(e) => {
            setNotice("");
            setError("");
            onChange(e.target.value);
          }}
        />
      )}
      {notice && (
        <p role="status" className="text-[11px] text-muted-foreground">
          {notice}
        </p>
      )}
      {(invalid || error) && (
        <p role="alert" className="text-xs text-destructive">
          {invalid || error}
        </p>
      )}
    </div>
  );
}
