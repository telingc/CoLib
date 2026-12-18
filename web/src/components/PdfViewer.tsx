import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, ChevronLeft, ChevronRight, Download, ZoomIn, ZoomOut } from "lucide-react";
import { Button } from "@/components/ui/button";
import { PdfSheet, type SheetSource } from "@/components/PdfSheet";
import { useReadingGestures } from "@/components/useReadingGestures";
import { markPage } from "@/lib/bookmark";
import { pdfFlow } from "@/lib/pdfFlow";
import { createPdfSlices } from "@/lib/pdfSlices";
import type { PdfViewPayload } from "@/lib/types";
import "./pdf.css";

interface PdfViewerProps {
  payload: PdfViewPayload;
  viewerId?: string;
  fetchPage: (bookSlug: string, page: number) => Promise<string>;
  canGoBack: boolean;
  onBack: () => void;
  onDownloadBook?: (bookSlug: string) => void;
}

export function PdfViewer(props: PdfViewerProps) {
  const { book_slug, updated, page } = props.payload;
  const key = JSON.stringify([book_slug, updated, page, props.viewerId]);
  const { fetchPage, ...other } = props;
  const slices = useMemo(
    () => createPdfSlices((n) => fetchPage(book_slug, n)),
    [key, fetchPage, book_slug],
  );
  return <BookReader key={key} {...other} slices={slices} />;
}

interface ReaderProps {
  payload: Pick<
    PdfViewPayload,
    "book_slug" | "title" | "page" | "updated" | "total_pages" | "chapters"
  >;
  viewerId?: string;
  slices: SheetSource;
  canGoBack?: boolean;
  onBack?: () => void;
  onDownloadBook?: (bookSlug: string) => void;
  jump?: { index: number };
}

export function BookReader({
  payload,
  viewerId,
  slices,
  canGoBack,
  onBack,
  onDownloadBook,
  jump,
}: ReaderProps) {
  const { book_slug: slug, title, updated, chapters } = payload;
  const total = Math.max(1, payload.total_pages || 1);
  const initial = Math.max(1, Math.min(total, payload.page || 1));
  const local = "getPage" in slices;
  const viewport = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(1);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [ratios, setRatios] = useState(() => new Map<number, number>());
  const measure = useCallback((n: number, ratio: number) => {
    if (Number.isFinite(ratio) && ratio > 0)
      setRatios((old) => (old.get(n) === ratio ? old : new Map(old).set(n, ratio)));
  }, []);
  const onRead = useCallback(
    (n: number) => {
      if (!local) markPage(viewerId, slug, total, n, updated);
    },
    [local, viewerId, slug, total, updated],
  );
  const flow = useMemo(() => pdfFlow(total, size, zoom, ratios), [total, size, zoom, ratios]);
  const [range, setRange] = useState({ current: initial, start: initial, end: initial });
  const { current: page } = range;
  const [draft, setDraft] = useState<string | null>(null);
  const cancel = useRef(false);

  // Keep the visible document point fixed across resize, zoom and late
  // measurements of pages above. Native scroll anchoring is off in this port.
  const anchor = useRef({ page: initial, offset: 0, center: 0.5 });
  const sync = useCallback(
    (el: HTMLDivElement) => {
      const y = Math.max(0, el.scrollTop);
      const n = flow.pageAt(y);
      anchor.current = {
        page: n,
        offset: (y - flow.top(n)) / flow.pageHeight(n),
        center: (el.scrollLeft + el.clientWidth / 2) / flow.contentWidth,
      };
      const next = flow.windowAt(y);
      setRange((old) =>
        old.current === next.current && old.start === next.start && old.end === next.end
          ? old
          : next,
      );
    },
    [flow],
  );

  useLayoutEffect(() => {
    const el = viewport.current!;
    if (!local && document.activeElement === document.body) el.focus({ preventScroll: true });
    function resize() {
      const width = el.clientWidth,
        height = el.clientHeight;
      if (width && height)
        setSize((old) => (old.width === width && old.height === height ? old : { width, height }));
    }
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    return () => observer.disconnect();
  }, [local]);

  useLayoutEffect(() => {
    const el = viewport.current;
    if (!size.width || !el) return;
    const { page, offset, center } = anchor.current;
    el.scrollTop = flow.top(page) + offset * flow.pageHeight(page);
    el.scrollLeft = center * flow.contentWidth - size.width / 2;
    sync(el);
  }, [size, flow, sync]);

  function goPage(next: number) {
    const el = viewport.current;
    if (!el) return;
    const index = Math.min(total, Math.max(1, next));
    el.scrollTo({ top: flow.top(index), left: 0, behavior: "instant" });
    sync(el);
    setDraft(null);
  }
  // Repeated proof marks may point to the same page. Honor each explicit
  // request once, keeping zoom and scroll untouched during normal editing.
  const jumped = useRef<typeof jump>(undefined);
  useLayoutEffect(() => {
    if (!jump || jump === jumped.current || !size.width) return;
    jumped.current = jump;
    if (jump.index >= 0 && jump.index < total) goPage(jump.index + 1);
  });
  useReadingGestures(viewport, (direction) => {
    const next = page + direction;
    if (next >= 1 && next <= total) goPage(next);
  });
  function commit() {
    const value = draft?.normalize("NFKC").trim();
    if (value && /^\d+$/.test(value)) goPage(Number(value));
    setDraft(null);
  }
  const chapter = chapters?.find((c) => page >= c.start_page && page <= c.end_page);
  const turnTitle = "滚动连续阅读，左右轻扫或用方向键翻页";

  return (
    <div className="pdf-reader mx-auto w-full min-w-0 max-w-4xl space-y-3">
      {!local && (
        <div className="flex min-w-0 items-center">
          {canGoBack && (
            <Button
              size="icon-sm"
              variant="ghost"
              className="-ml-1.5 mr-1 text-muted-foreground"
              aria-label="返回"
              title="返回"
              onClick={onBack}
            >
              <ArrowLeft />
            </Button>
          )}
          <h1
            className="min-w-0 flex-1 truncate text-lg font-semibold tracking-tight"
            title={title}
          >
            {title}
          </h1>
          {onDownloadBook && (
            <Button
              size="icon-sm"
              variant="ghost"
              className="ml-1 text-muted-foreground"
              aria-label="下载整本"
              title="下载整本"
              onClick={() => onDownloadBook(slug)}
            >
              <Download />
            </Button>
          )}
        </div>
      )}
      <div className="panel-surface overflow-hidden rounded-xl border">
        <div className="pdf-toolbar flex flex-wrap items-center justify-between gap-1 border-b px-2 py-1.5 text-muted-foreground">
          <div className="inline-flex items-center">
            <Button
              variant="ghost"
              size="icon-sm"
              title="上一页 (←)"
              aria-label="上一页"
              disabled={page <= 1}
              onClick={() => goPage(page - 1)}
            >
              <ChevronLeft />
            </Button>
            <div className="flex items-center gap-1 text-xs tabular-nums" title={turnTitle}>
              <input
                type="text"
                inputMode="numeric"
                aria-label="页码"
                autoComplete="off"
                className="h-7 rounded-md border bg-background px-1 text-center text-[13px] text-foreground tabular-nums"
                style={{ width: Math.max(4, String(total).length + 2) + "ch" }}
                value={draft ?? String(page)}
                onChange={(e) => setDraft(e.currentTarget.value)}
                onFocus={(e) => {
                  cancel.current = false;
                  e.currentTarget.select();
                }}
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing) return;
                  if (e.key === "Enter") {
                    e.preventDefault();
                    e.stopPropagation();
                    commit();
                    cancel.current = true;
                    viewport.current?.focus({ preventScroll: true });
                  } else if (e.key === "Escape") {
                    e.preventDefault();
                    e.stopPropagation();
                    cancel.current = true;
                    setDraft(null);
                    viewport.current?.focus({ preventScroll: true });
                  }
                }}
                onBlur={() => {
                  if (!cancel.current) commit();
                  cancel.current = false;
                }}
              />
              <span>/ {total}</span>
            </div>
            <Button
              variant="ghost"
              size="icon-sm"
              title="下一页 (→)"
              aria-label="下一页"
              disabled={page >= total}
              onClick={() => goPage(page + 1)}
            >
              <ChevronRight />
            </Button>
          </div>
          {!!chapters?.length && (
            <select
              className="pdf-chapters h-8 min-w-0 flex-1 truncate rounded-md bg-transparent px-1.5 text-xs"
              aria-label="书签跳转"
              value={chapter?.num ?? ""}
              onChange={(e) => {
                const ch = chapters.find((c) => c.num === Number(e.currentTarget.value));
                if (ch) goPage(ch.start_page);
              }}
            >
              <option value="" disabled>
                跳至章节
              </option>
              {chapters.map((ch) => (
                <option key={ch.num} value={ch.num}>
                  {ch.title} (pp.{ch.start_page}-{ch.end_page})
                </option>
              ))}
            </select>
          )}
          <div className="inline-flex items-center">
            <Button
              variant="ghost"
              size="icon-sm"
              title="缩小"
              aria-label="缩小"
              disabled={zoom <= 0.7}
              onClick={() => setZoom((z) => Math.max(0.7, +(z - 0.15).toFixed(2)))}
            >
              <ZoomOut />
            </Button>
            <Button
              variant="ghost"
              size="xs"
              aria-label="恢复适合页宽"
              title="恢复适合页宽"
              onClick={() => setZoom(1)}
              className="w-10 px-0 text-xs font-normal tabular-nums"
            >
              {Math.round(zoom * 100)}%
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              title="放大"
              aria-label="放大"
              disabled={zoom >= 2}
              onClick={() => setZoom((z) => Math.min(2, +(z + 0.15).toFixed(2)))}
            >
              <ZoomIn />
            </Button>
          </div>
        </div>
        <div
          ref={viewport}
          tabIndex={0}
          role="region"
          aria-label={"第 " + page + " 页，" + turnTitle + "，放大后可平移"}
          aria-keyshortcuts="ArrowLeft ArrowRight PageUp PageDown"
          className="reading-body pdf-viewport"
          data-fit={flow.contentWidth <= size.width}
          onScroll={(e) => sync(e.currentTarget)}
        >
          {size.width > 0 && (
            <div
              className="relative"
              style={{ width: flow.contentWidth, height: flow.contentHeight }}
            >
              {Array.from({ length: range.end - range.start + 1 }, (_, i) => {
                const n = range.start + i;
                return (
                  <PdfSheet
                    key={n}
                    page={n}
                    current={page === n}
                    title={title}
                    width={flow.width}
                    height={flow.pageHeight(n)}
                    top={flow.top(n)}
                    slices={slices}
                    onMeasure={measure}
                    onRead={onRead}
                  />
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
