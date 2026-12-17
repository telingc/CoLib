import { useId, useRef, useState } from "react";
import { FileUp, PenLine, Plus, Eye } from "lucide-react";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { Button } from "@/components/ui/button";

const MAX_BYTES = 64 * 1024;
export function bodyError(text: string) {
  if (text.includes("\0")) return "题面不能包含二进制数据。";
  if (new TextEncoder().encode(text).length > MAX_BYTES) return "题面超过 64 KiB，请精简后再提交。";
  return "";
}

interface EditorProps {
  value: string;
  onChange: (markdown: string, heading?: string) => void;
  disabled: boolean;
  editing?: boolean;
  useHeading?: boolean;
}

// Files stay in memory until the member explicitly publishes or saves.
export function BountyMarkdownEditor({
  value,
  onChange,
  disabled,
  editing,
  useHeading,
}: EditorProps) {
  const input = useRef<HTMLInputElement>(null);
  const id = useId();
  const [expanded, setExpanded] = useState(!!editing || !!value);
  const [preview, setPreview] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const invalid = bodyError(value);

  async function load(file: File) {
    setError("");
    setNotice("");
    try {
      if (!/\.(md|markdown)$/i.test(file.name) || file.size > MAX_BYTES)
        throw new Error("请选择不超过 64 KiB 的 .md 或 .markdown 文件。");
      const source = new TextDecoder("utf-8", { fatal: true })
        .decode(await file.arrayBuffer())
        .replace(/\r\n?/g, "\n");
      if (!input.current) return;
      const problem = bodyError(source);
      if (problem) throw new Error(problem);
      const text = source.replace(/^---[ \t]*\n[\s\S]*?\n(?:---|\.\.\.)[ \t]*(?:\n|$)/, "");
      if (!text.trim()) throw new Error("文件中没有可导入的题面。");
      const heading = useHeading && !value.trim() && text.match(/^\s*#\s+([^\n]+)(?:\n|$)/);
      const body = heading ? text.slice(heading[0].length).replace(/^\n+/, "") : text;
      const merged = value.trim() ? value.trimEnd() + "\n\n" + body : body;
      const overflow = bodyError(merged);
      if (overflow) throw new Error(overflow);
      onChange(merged, heading ? heading[1].trim() : undefined);
      setNotice(
        (text !== source ? "已略过文件头元数据。" : "") + "内容仅在本机预览，提交前请检查。",
      );
      setExpanded(true);
      setPreview(false);
    } catch (reason) {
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
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center justify-between gap-1">
        {expanded ? (
          <div className="flex items-center gap-1">
            <label htmlFor={id} className="text-xs font-medium">
              题面
            </label>
            <Button
              type="button"
              variant="ghost"
              size="xs"
              disabled={disabled || (!preview && (!value.trim() || !!invalid))}
              onClick={() => setPreview(!preview)}
            >
              {preview ? <PenLine /> : <Eye />}
              {preview ? "编辑题面" : "预览题面"}
            </Button>
          </div>
        ) : (
          <Button
            type="button"
            size="xs"
            variant="ghost"
            disabled={disabled}
            onClick={() => setExpanded(true)}
          >
            <Plus />
            添加题面
          </Button>
        )}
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
      {expanded &&
        (preview ? (
          <div
            className="reading-body max-h-[40dvh] overflow-auto rounded-lg border bg-background p-3"
            aria-label="题面预览"
          >
            <MarkdownRenderer markdown={value} textOnlyLinks omitImages />
          </div>
        ) : (
          <textarea
            id={id}
            aria-label="Markdown 题面"
            className="reading-body block min-h-28 w-full resize-y rounded-lg border bg-background p-3 text-sm leading-relaxed"
            autoFocus={!value && !editing}
            rows={editing ? 9 : 5}
            disabled={disabled}
            value={value}
            placeholder="写下背景、问题和验收条件。支持 Markdown、公式和 [[笔记链接]]。"
            onChange={(e) => {
              setNotice("");
              setError("");
              onChange(e.target.value);
            }}
          />
        ))}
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
