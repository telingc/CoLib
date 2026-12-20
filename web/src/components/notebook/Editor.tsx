import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  ArrowLeft,
  ArrowRight,
  Ellipsis,
  Eye,
  FileUp,
  LockKeyhole,
  PencilLine,
  Trash2,
} from "lucide-react";
import { Button } from "../ui/button";
import { Ink } from "./Content";
import { clearInput, keepInput, readInput } from "./recovery";
import { requestKey, errorText, type Proposal, type RawInput } from "./types";

interface Props {
  toolbar: HTMLElement | null;
  initial: Proposal;
  maxBytes: number;
  today: string;
  busy: boolean;
  save: (req: Proposal, requestId?: string) => void;
  scope?: string;
  fresh?: boolean;
  cancel: () => void;
}

function heading(text: string) {
  return text.match(/^# +([^\r\n]+)/m)?.[1].trim();
}

function inferredTitle(text: string) {
  const body = text.replace(/^---\r?\n[\s\S]*?\r?\n(?:---|\.\.\.)\s*/, "");
  return (
    Array.from(
      body
        .trim()
        .split(/\r?\n/, 1)[0]
        .replace(/^[-#>*\s]+/, ""),
    )
      .slice(0, 46)
      .join("") || "随手记"
  );
}

function originalDay(text: string, file: string, today: string) {
  const meta = text.match(/^---\r?\n([\s\S]*?)\r?\n(?:---|\.\.\.)\s*(?:\r?\n|$)/)?.[1] ?? "";
  const dates = Array.from(
    meta.matchAll(
      /^(?:note_date|date|created|created_at|笔记日期|学习日期|创建日期|日期)[ \t]*[:：][ \t]*['"]?(\d{4}-\d{2}-\d{2})(?!\d)/gim,
    ),
    (m) => m[1],
  );
  const filenameDate = file.match(/^(\d{4}-\d{2}-\d{2})(?=[-_ .])/)?.[1];
  if (filenameDate) dates.push(filenameDate);
  const day = dates[0];
  return day &&
    day >= "0001-01-01" &&
    day <= today &&
    new Set(dates).size === 1 &&
    Number.isFinite(Date.parse(day)) &&
    new Date(day).toISOString().slice(0, 10) === day
    ? day
    : today;
}

export function Editor({
  toolbar,
  initial,
  maxBytes,
  today,
  busy,
  save,
  cancel,
  scope,
  fresh,
}: Props) {
  const [recovered] = useState(() => (fresh ? readInput(scope) : undefined));
  const [raw, setRaw] = useState(recovered?.raw ?? initial.raw);
  const identity = useRef(recovered?.id ?? "");
  const [stored, saved] = useState<boolean | undefined>(recovered ? true : undefined);
  const [wikis, setWikis] = useState(initial.wiki_updates ?? []);
  const changed = useMemo(
    () =>
      fresh
        ? !!(raw?.content || raw?.title)
        : JSON.stringify([raw, wikis]) !==
          JSON.stringify([initial.raw, initial.wiki_updates ?? []]),
    [fresh, raw, wikis, initial],
  );
  const [preview, setPreview] = useState(false);
  const [reading, setReading] = useState(false);
  const [error, setError] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const revision = !!raw?.revision_of;
  const organize = !!raw && !wikis.length;
  const [dateTouched, setDateTouched] = useState(!!raw?.content);
  const handwritten = raw?.kind === "handwritten";
  const h1 = raw && heading(raw.content);
  const disabled = busy || reading;
  const [options, setOptions] = useState(false);
  const more = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  function back() {
    if (disabled) return;
    setOptions(false);
    if (leaving) return setLeaving(false);
    if (!changed || (stored && readInput(scope)?.id === identity.current)) return cancel();
    setLeaving(true);
  }
  useEffect(() => {
    if (!options) return;
    function close(e: PointerEvent) {
      if (!more.current?.contains(e.target as Node)) setOptions(false);
    }
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [options]);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (e.key !== "Escape" || e.isComposing || e.defaultPrevented) return;
      e.preventDefault();
      e.stopPropagation();
      if (options) {
        setOptions(false);
        trigger.current?.focus();
      } else back();
    }
    const warn = (e: BeforeUnloadEvent) => {
      if (!disabled && (!changed || (stored && readInput(scope)?.id === identity.current))) return;
      e.preventDefault();
      e.returnValue = true;
    };
    window.addEventListener("keydown", key, true);
    window.addEventListener("beforeunload", warn);
    return () => {
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("beforeunload", warn);
    };
  });
  const update = (change: Partial<RawInput>) => {
    if (!raw) return;
    const next = { ...raw, ...change };
    setRaw(next);
    if (fresh) {
      const old = identity.current;
      identity.current = requestKey("manual");
      if (next.title || next.content) {
        const kept = keepInput(scope, { raw: next, id: identity.current, updated: Date.now() });
        if (!kept) clearInput(scope, old);
        saved(kept);
      } else {
        clearInput(scope, old);
        saved(undefined);
      }
    }
    setConfirmed(false);
    setError("");
  };
  async function load(files: FileList | null) {
    if (disabled || !files?.length) return;
    setReading(true);
    try {
      if (files.length !== 1) throw Error("一次请选择一份原稿。");
      const file = files[0];
      if (!/\.(md|markdown|txt)$/i.test(file.name)) throw Error("请选择 Markdown 或纯文本文件。");
      if (file.size > maxBytes) throw Error("文件超过本次上传大小限制。");
      const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
      if (!text.trim() || text.includes("\0")) throw Error("文件为空或不是可读的 UTF-8 文本。");
      const day = originalDay(text, file.name, today);
      update({
        title: heading(text) || file.name.replace(/\.[^.]+$/, ""),
        content: text,
        ...(!revision && !dateTouched ? { note_date: day } : {}),
      });
    } catch (e) {
      setError(e instanceof TypeError ? "无法读取该文件，请使用 UTF-8 编码。" : errorText(e));
    } finally {
      setReading(false);
    }
  }
  function submit() {
    if (raw) {
      if (!raw.content.trim()) return setError("请写下一句想法或选择笔记文件。");
      if (new TextEncoder().encode(raw.content).length > maxBytes)
        return setError("原稿超过大小限制，请拆分后上传。");
      if (raw.note_date && raw.note_date > today) return setError("学习日期不能晚于今天。");
      if (handwritten && !confirmed) return setError("请先核对手写转写内容。");
    }
    setError("");
    save(
      {
        raw: raw
          ? {
              ...raw,
              title: h1 || raw.title.trim() || inferredTitle(raw.content),
              note_date: raw.note_date || (revision ? undefined : today),
              ...(handwritten ? { transcription_confirmed: true } : {}),
            }
          : undefined,
        wiki_updates: wikis,
      },
      fresh ? identity.current || requestKey("manual") : undefined,
    );
  }
  return (
    <>
      {toolbar &&
        createPortal(
          <>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="返回"
              title="返回"
              disabled={disabled}
              onClick={back}
            >
              <ArrowLeft />
            </Button>
            <h1>
              {revision
                ? "上传新版"
                : wikis.length && !raw
                  ? "补充 Wiki"
                  : wikis.length
                    ? "编辑建议"
                    : "上传笔记"}
            </h1>
            <div className="flex-1" />
            <Button
              size="xs"
              variant="ghost"
              aria-pressed={preview}
              onClick={() => setPreview((v) => !v)}
            >
              {preview ? (
                <>
                  <PencilLine />
                  继续编辑
                </>
              ) : (
                <>
                  <Eye />
                  本地预览
                </>
              )}
            </Button>
            {changed && !leaving && (
              <div
                ref={more}
                className="relative"
                onBlur={(e) => {
                  if (!e.currentTarget.contains(e.relatedTarget)) setOptions(false);
                }}
              >
                <Button
                  ref={trigger}
                  size="icon-sm"
                  variant="ghost"
                  aria-label="更多编辑操作"
                  aria-expanded={options}
                  disabled={disabled}
                  onClick={() => setOptions((v) => !v)}
                >
                  <Ellipsis />
                </Button>
                {options && (
                  <div className="absolute top-full right-0 z-20 mt-1 rounded-lg border bg-popover p-1 shadow-md">
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={disabled}
                      onClick={() => {
                        setOptions(false);
                        setLeaving(true);
                      }}
                    >
                      <Trash2 />
                      放弃本次输入
                    </Button>
                  </div>
                )}
              </div>
            )}
          </>,
          toolbar,
        )}
      <div className="nb-body nb-form" inert={leaving} key={String(preview)}>
        {raw &&
          (preview ? (
            <Ink text={raw.content} />
          ) : (
            <>
              <button
                className="nb-drop"
                type="button"
                disabled={disabled}
                onClick={() => input.current?.click()}
                onDragOver={(e) => e.preventDefault()}
                onDrop={(e) => {
                  e.preventDefault();
                  void load(e.dataTransfer.files);
                }}
              >
                <FileUp size={17} />
                {reading
                  ? "正在读取…"
                  : raw.content
                    ? "选择文件替换编辑区内容"
                    : "选择或拖入 Markdown 文件"}
              </button>
              <input
                type="file"
                accept=".md,.markdown,.txt"
                ref={input}
                className="hidden"
                aria-label="选择原稿文件"
                onChange={(e) => {
                  void load(e.currentTarget.files);
                  e.currentTarget.value = "";
                }}
              />
              <div className="nb-fields">
                <label>
                  笔记标题
                  <input
                    value={h1 || raw.title}
                    readOnly={!!h1}
                    disabled={disabled}
                    placeholder="留空时取正文首行"
                    onChange={(e) => update({ title: e.target.value })}
                  />
                </label>
                <label>
                  学习日期
                  <input
                    type="date"
                    value={raw.note_date ?? ""}
                    max={today}
                    disabled={disabled || revision}
                    onChange={(e) => {
                      setDateTouched(true);
                      update({ note_date: e.target.value });
                    }}
                    onBlur={() => !raw.note_date && update({ note_date: today })}
                  />
                </label>
              </div>
              <label>
                原稿正文
                <textarea
                  className="nb-textarea"
                  spellCheck={false}
                  disabled={disabled}
                  placeholder="一句想法也可以。留一点上下文，让同伴知道你在想什么。"
                  value={raw.content}
                  onChange={(e) => {
                    const content = e.target.value;
                    update({
                      content,
                      ...(!dateTouched && !revision && !raw.content
                        ? { note_date: originalDay(content, "", today) }
                        : {}),
                    });
                  }}
                />
              </label>
              {h1 && <p className="nb-muted">标题取自正文的第一行一级标题，可在正文中修改。</p>}
              {revision && <p className="nb-muted">沿用首稿的学习日期。确认后会新增一个版本。</p>}
            </>
          ))}
        {!raw && wikis.length > 0 && (
          <p className="nb-hint">
            你在编辑共享
            Wiki，所有成员的原稿都会保留。请保留有效推导和引文，新观点可另起一节。下一步可对照原文。
          </p>
        )}
        {wikis.map((w, i) => (
          <section key={w.slug}>
            <h3>Wiki · {w.slug}</h3>
            {preview ? (
              <Ink text={w.markdown_body} />
            ) : (
              <label>
                完整正文
                <textarea
                  className="nb-textarea"
                  value={w.markdown_body}
                  disabled={disabled}
                  spellCheck={false}
                  onChange={(e) =>
                    setWikis((list) =>
                      list.map((v, j) => (i === j ? { ...v, markdown_body: e.target.value } : v)),
                    )
                  }
                />
              </label>
            )}
          </section>
        ))}
        {handwritten && (
          <label className="nb-check">
            <input
              type="checkbox"
              checked={confirmed}
              onChange={(e) => setConfirmed(e.target.checked)}
            />
            我已核对手写转写内容
          </label>
        )}
        <p className="nb-hint">
          <LockKeyhole />
          {organize
            ? "笔记将同步至个人待确认区，由本机 Agent 整理 Wiki。你确认后才与小组共享。"
            : "仅本人可见，确认后才与小组共享。"}
        </p>
      </div>
      {fresh && stored !== undefined && (
        <p className={stored ? "nb-saved" : "nb-error"} role="status">
          {busy
            ? "请等待保存回执。"
            : stored
              ? recovered
                ? "已恢复上次输入 · 更改暂存在本机"
                : "已暂存到本机 · 7 天内可恢复"
              : "宿主未允许本机暂存，关闭前请保存原文。"}
        </p>
      )}
      {error && (
        <p role="alert" className="nb-error">
          {error}
        </p>
      )}
      <div className="nb-actions">
        {leaving ? (
          <>
            <span className="text-xs" role="alert">
              {stored ? "放弃本次输入并清除暂存？" : "更改尚未保存，放弃本次输入？"}
            </span>
            <div className="flex-1" />
            <Button autoFocus variant="ghost" size="sm" onClick={() => setLeaving(false)}>
              继续编辑
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={disabled}
              onClick={() => {
                if (fresh) clearInput(scope, identity.current);
                cancel();
              }}
            >
              确认放弃
            </Button>
          </>
        ) : (
          <>
            <div className="flex-1" />
            <Button size="sm" disabled={disabled} onClick={submit}>
              {busy ? "保存中…" : organize ? "开始整理" : "保存并预览"}
              <ArrowRight />
            </Button>
          </>
        )}
      </div>
    </>
  );
}
