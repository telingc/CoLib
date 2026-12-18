import { memo, useEffect, useRef, useState } from "react";
import * as pdfjs from "pdfjs-dist";
import * as pdfjsWorker from "pdfjs-dist/build/pdf.worker.mjs";
import { Button } from "@/components/ui/button";
import type { PdfSlices } from "@/lib/pdfSlices";
import { inset } from "@/lib/pdfFlow";

// The single-file MCP App has no network or Worker URL under its CSP.
(globalThis as { pdfjsWorker?: unknown }).pdfjsWorker = pdfjsWorker;

export type SheetSource = PdfSlices | pdfjs.PDFDocumentProxy;

interface SheetProps {
  slices: SheetSource;
  title: string;
  page: number;
  current: boolean;
  top: number;
  width: number;
  height: number;
  onMeasure: (page: number, ratio: number) => void;
  onRead: (page: number) => void;
}

const describe = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));

export const PdfSheet = memo(function PdfSheet({
  slices,
  title,
  page,
  current,
  top,
  width,
  height,
  onMeasure,
  onRead,
}: SheetProps) {
  const [pdf, setPdf] = useState<pdfjs.PDFPageProxy>();
  const [error, setError] = useState("");
  const [ready, setReady] = useState(false);
  const [retry, setRetry] = useState(0);
  const image = useRef<HTMLDivElement>(null);
  const priority = useRef(current);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let task: ReturnType<typeof pdfjs.getDocument> | undefined;
    async function load() {
      try {
        let sheet: pdfjs.PDFPageProxy;
        if ("getPage" in slices) {
          // The private proofreader holds one local document, never MCP slices.
          sheet = await slices.getPage(page);
        } else {
          const data = await slices.request(page, signal, priority.current);
          if (signal.aborted) return;
          task = pdfjs.getDocument({ data: data.slice(), useSystemFonts: true });
          const doc = await task.promise;
          if (signal.aborted) return;
          sheet = await doc.getPage(1);
        }
        if (signal.aborted) return;
        const box = sheet.getViewport({ scale: 1 });
        onMeasure(page, box.height / box.width);
        setPdf(sheet);
      } catch (reason) {
        if (!signal.aborted) setError(describe(reason));
      }
    }
    // A rapid flick can cross many pages. Skip speculative work that has
    // already left the viewport by the time its timer would fire.
    const timer = window.setTimeout(load, priority.current || retry ? 0 : 110);
    return () => {
      clearTimeout(timer);
      controller.abort();
      void task?.destroy().catch(() => {});
    };
  }, [slices, page, onMeasure, retry]);

  useEffect(() => {
    if (pdf && "getPage" in slices)
      return () => {
        pdf.cleanup();
      };
  }, [pdf, slices]);

  useEffect(() => {
    const holder = image.current;
    if (!pdf || !holder || !width) return;
    const viewport = pdf.getViewport({ scale: width / pdf.getViewport({ scale: 1 }).width });
    // Preserve the CSS scroll range of long scans while bounding the bitmap.
    const density = Math.min(
      window.devicePixelRatio || 1,
      2,
      Math.sqrt(8_388_608 / (viewport.width * viewport.height)),
      8192 / Math.max(viewport.width, viewport.height),
    );
    // Draw off-DOM. During a zoom the previous canvas stays readable.
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.floor(viewport.width * density));
    canvas.height = Math.max(1, Math.floor(viewport.height * density));
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", title + " · 第 " + page + " 页");
    canvas.style.aspectRatio = viewport.width + " / " + viewport.height;
    let cancelled = false;
    const task = pdf.render({ canvas, viewport, transform: [density, 0, 0, density, 0, 0] });
    void task.promise.then(
      () => {
        if (cancelled) return;
        holder.replaceChildren(canvas);
        setReady(true);
        setError("");
      },
      (reason) => {
        if (!cancelled) setError(describe(reason));
      },
    );
    return () => {
      cancelled = true;
      task.cancel();
    };
  }, [pdf, width, page, title]);

  useEffect(() => {
    if (current && ready && !error) onRead(page);
  }, [current, ready, error, page, onRead]);

  return (
    <div
      data-pdf-page={page}
      aria-current={current ? "page" : undefined}
      aria-busy={!ready && !error}
      style={{ top: top + inset, width, height }}
      className="pdf-sheet"
    >
      <div className="pdf-image" ref={image} />
      {error ? (
        <div
          role="alert"
          className="pdf-status gap-2 px-4 text-center text-xs break-words text-destructive"
        >
          <p>
            第 {page} 页加载失败，{error}
          </p>
          <Button
            size="xs"
            variant="secondary"
            onClick={() => {
              if ("forget" in slices) slices.forget(page);
              setPdf(undefined);
              setError("");
              setRetry((n) => n + 1);
            }}
          >
            重试
          </Button>
        </div>
      ) : (
        !ready && (
          <div className="pdf-status text-xs text-muted-foreground">
            <span className="motion-safe:animate-pulse">正在加载第 {page} 页…</span>
          </div>
        )
      )}
    </div>
  );
});
