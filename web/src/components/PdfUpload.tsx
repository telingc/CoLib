import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import { Check, ExternalLink, FileUp, Upload, X } from "lucide-react";
import { Button } from "./ui/button";
import { formats, type Format } from "@/lib/library";
import { authorize, postPdf, type Authorize, type exchangePage } from "@/lib/manualPdf";
import { cn } from "@/lib/utils";

type Row = {
  file: File;
  id: number;
  kind: Format;
  title: string;
  progress?: number;
  pages?: number;
  error?: string;
};
type PageAccess = Awaited<ReturnType<typeof exchangePage>>;

export function PdfUpload({ show }: { show: () => void }) {
  return (
    <Button
      size="xs"
      variant="ghost"
      className="text-muted-foreground"
      aria-haspopup="dialog"
      onClick={show}
    >
      <Upload /> 上传 PDF
    </Button>
  );
}

export function UploadDialog({ app, close }: { app: App; close: () => void }) {
  const modal = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const node = modal.current!;
    node.showModal();
    return () => node.close();
  }, []);
  const openPage = async () => {
    const { base, grant } = await authorize(app, true);
    const url = base + "/upload#" + grant;
    if (app.getHostCapabilities()?.openLinks) {
      const res = await app.openLink({ url });
      if (res.isError) throw new Error("宿主未能打开独立上传页。");
    } else {
      // Some embedded hosts expose normal links but no ui/open-link.
      const link = document.createElement("a");
      link.href = url;
      link.rel = "noopener noreferrer";
      link.target = "_blank";
      link.click();
    }
  };
  return (
    <dialog
      ref={modal}
      data-upload-window=""
      aria-label="上传 PDF"
      onCancel={(e) => {
        e.preventDefault();
        if (!modal.current?.querySelector("[aria-busy=true]")) close();
      }}
      className="fixed inset-0 m-auto max-h-[90dvh] w-[min(32rem,94vw)] overflow-y-auto overscroll-contain rounded-2xl border bg-background p-4 text-foreground shadow-xl backdrop:bg-black/25 sm:p-5"
    >
      <UploadQueue close={close} openPage={openPage} ticket={() => authorize(app)} />
    </dialog>
  );
}

export function UploadPage({ exchange }: { exchange: Promise<PageAccess> }) {
  const [access, setAccess] = useState<PageAccess>();
  const [error, setError] = useState("");
  useEffect(() => {
    void exchange.then(setAccess, (reason) =>
      setError(
        reason instanceof TypeError ? "无法连接上传服务，请从图书馆重新打开。" : reason.message,
      ),
    );
  }, [exchange]);
  return (
    <main className="mx-auto max-w-xl px-4 pt-[8vh] pb-8">
      <div className="panel-surface rounded-2xl border p-5 sm:p-6">
        {access ? (
          <UploadQueue ticket={access.ticket} access={access} />
        ) : (
          <p role="status" className="text-sm">
            {error || "正在核对上传权限…"}
          </p>
        )}
      </div>
      <p className="p-3 text-right text-xs font-semibold text-muted-foreground">CoLib</p>
    </main>
  );
}

function UploadQueue({
  ticket,
  access,
  close,
  openPage,
}: {
  ticket: Authorize;
  access?: PageAccess;
  close?: () => void;
  openPage?: () => Promise<void>;
}) {
  const [items, setItems] = useState<Row[]>([]);
  const [alert, setAlert] = useState("");
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const [opening, setOpening] = useState(false);
  const counter = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const abort = useRef<AbortController | null>(null);
  useEffect(() => () => abort.current?.abort(), []);
  const update = (id: number, fields: Partial<Row>) =>
    setItems((rows) => rows.map((row) => (row.id === id ? { ...row, ...fields } : row)));
  const pending = items.filter((item) => item.pages == null);
  const incomplete = pending.some((item) => !item.title.trim());
  const finished = items.length > 0 && !pending.length;
  const locked = busy || opening;
  function select(files: FileList | null) {
    if (locked || !files) return;
    const accepted: Row[] = [];
    const warnings = new Set<string>();
    for (const file of files) {
      if (!/\.pdf$/i.test(file.name) || !file.size) {
        warnings.add("已跳过空文件或非 PDF 文件。");
        continue;
      }
      if (access && file.size > access.max) {
        warnings.add("已跳过超出单份大小限制的文件。");
        continue;
      }
      if (
        [...accepted, ...pending].some(
          (i) =>
            i.file.name === file.name &&
            i.file.size === file.size &&
            i.file.lastModified === file.lastModified,
        )
      ) {
        warnings.add("已跳过队列中重复的文件。");
        continue;
      }
      const title = file.name.slice(0, -4).slice(0, 120);
      const kind = /讲义|课件|handout|lecture|slides/i.test(title)
        ? "lecture"
        : /论文|paper|preprint|arxiv/i.test(title)
          ? "paper"
          : "book";
      accepted.push({ file, title, kind, id: ++counter.current });
    }
    setAlert([...warnings].join(""));
    setItems((rows) => [...rows, ...accepted]);
  }

  async function upload() {
    if (locked || !pending.length || incomplete || abort.current) return;
    const controller = new AbortController();
    abort.current = controller;
    setBusy(true);
    setAlert("");
    try {
      for (const item of pending) {
        if (controller.signal.aborted) break;
        update(item.id, { progress: 0, error: undefined });
        try {
          const pages = await postPdf(item, ticket, controller.signal, (progress) =>
            update(item.id, { progress }),
          );
          update(item.id, { pages, progress: undefined });
          window.dispatchEvent(new Event("colib-written"));
        } catch (reason) {
          update(item.id, {
            error: reason instanceof Error ? reason.message : "上传失败",
            progress: undefined,
          });
        }
      }
    } finally {
      abort.current = null;
      setBusy(false);
    }
  }

  return (
    <div aria-busy={locked} className="min-w-0 space-y-4">
      <header className="flex items-center justify-between">
        <h2 className="text-base font-semibold">上传 PDF</h2>
        {close && (
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="关闭上传"
            disabled={locked}
            onClick={close}
          >
            <X />
          </Button>
        )}
      </header>
      {access && (
        <p className="text-xs text-muted-foreground">
          @{access.member} · 单份上限 {Math.ceil(access.max / 1048576)} MB · 本页可提交{" "}
          {access.count} 次，15 分钟内有效
        </p>
      )}
      <input
        type="file"
        hidden
        ref={input}
        accept=".pdf,application/pdf"
        multiple
        aria-label="选择 PDF 文件"
        onChange={(e) => {
          select(e.currentTarget.files);
          e.currentTarget.value = "";
        }}
      />
      <button
        type="button"
        disabled={locked}
        onClick={() => input.current?.click()}
        onDragOver={(e) => {
          e.preventDefault();
          if (!locked) setDragging(true);
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragging(false);
          select(e.dataTransfer.files);
        }}
        className={cn(
          "flex w-full flex-col items-center gap-1.5 rounded-xl border border-dashed py-5 text-sm transition-colors hover:bg-muted/70 disabled:opacity-60",
          dragging ? "border-foreground bg-muted" : "border-foreground/25 bg-muted/30",
        )}
      >
        <FileUp className="pointer-events-none size-5 text-muted-foreground" />
        选择文件或拖到这里
        <span className="pointer-events-none text-xs text-muted-foreground">
          可多选，确认后加入图书馆
        </span>
      </button>
      {alert && (
        <p role="alert" className="text-xs text-destructive">
          {alert}
        </p>
      )}
      <ul className="max-h-[42dvh] space-y-3 overflow-y-auto overscroll-contain px-0.5">
        {items.map((item) => (
          <li key={item.id} className="min-w-0 space-y-1.5 py-0.5">
            {item.pages != null ? (
              <p className="flex items-center gap-2 text-sm">
                <Check className="size-4 shrink-0" />
                <span className="truncate">{item.title}</span>
                <span className="ml-auto shrink-0 text-xs text-muted-foreground">
                  已入馆 · {item.pages} 页
                </span>
              </p>
            ) : (
              <>
                <div className="flex items-center gap-1.5">
                  <input
                    aria-label={"书名 " + item.file.name}
                    disabled={locked}
                    type="text"
                    placeholder="书名"
                    maxLength={120}
                    className="h-8 min-w-0 flex-1 rounded-md border bg-background px-2 text-sm"
                    value={item.title}
                    onChange={(e) => update(item.id, { title: e.target.value, error: undefined })}
                  />
                  <select
                    aria-label={"类别 " + item.file.name}
                    disabled={locked}
                    className="h-8 rounded-md border bg-background px-1 text-xs"
                    value={item.kind}
                    onChange={(e) => update(item.id, { kind: e.target.value as Format })}
                  >
                    {Object.entries(formats).map(([k, v]) => (
                      <option key={k} value={k}>
                        {v}
                      </option>
                    ))}
                  </select>
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    aria-label={"移除 " + item.file.name}
                    disabled={locked}
                    onClick={() => setItems((rows) => rows.filter((i) => i.id !== item.id))}
                  >
                    <X />
                  </Button>
                </div>
                <div className="flex items-center gap-2 text-xs text-muted-foreground">
                  <span className="truncate">{item.file.name}</span>
                  <span className="ml-auto shrink-0">
                    {Math.max(0.01, item.file.size / 1048576).toFixed(2)} MB
                  </span>
                </div>
                {item.progress != null && (
                  <div className="flex items-center gap-2 text-xs">
                    <progress
                      className="h-1.5 min-w-0 flex-1 accent-foreground"
                      max={100}
                      value={item.progress}
                      aria-label="上传进度"
                    />
                    {item.progress === 100 ? "正在编目…" : item.progress + "%"}
                  </div>
                )}
                {item.error && (
                  <p role="alert" className="text-xs text-destructive">
                    {item.error}
                  </p>
                )}
              </>
            )}
          </li>
        ))}
      </ul>
      {finished && (
        <p role="status" className="text-xs text-muted-foreground">
          已全部入馆。{access && "可以关闭此页，回到看板查看。"}
        </p>
      )}
      <footer className="flex flex-wrap items-center justify-between gap-2">
        {openPage && (
          <Button
            size="xs"
            variant="ghost"
            className="text-muted-foreground"
            disabled={locked}
            onClick={async () => {
              setAlert("");
              setOpening(true);
              try {
                await openPage();
              } catch {
                setAlert("无法打开独立上传页，请检查宿主是否允许打开链接。");
              } finally {
                setOpening(false);
              }
            }}
          >
            <ExternalLink /> 在独立页面上传
          </Button>
        )}
        {busy ? (
          <Button variant="outline" size="sm" onClick={() => abort.current?.abort()}>
            停止上传
          </Button>
        ) : finished && close ? (
          <Button size="sm" onClick={close}>
            完成
          </Button>
        ) : (
          <Button
            size="sm"
            className="ml-auto"
            onClick={upload}
            disabled={!pending.length || incomplete || locked}
          >
            确认上传{pending.length ? " " + pending.length + " 份" : ""}
          </Button>
        )}
      </footer>
    </div>
  );
}
