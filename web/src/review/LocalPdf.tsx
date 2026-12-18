import { useEffect, useState } from "react";
import {
  getDocument,
  PDFDataRangeTransport,
  type PDFDocumentProxy,
  type PDFDocumentLoadingTask,
} from "pdfjs-dist";
import { BookReader } from "@/components/PdfViewer";
import { Button } from "@/components/ui/button";
import type { Source } from "./local";

// Scans can contain hundreds of pages. Read byte ranges from the selected
// file without making a second full-sized buffer or starting a web server.
const chunk = 128 * 1024;
class FileRanges extends PDFDataRangeTransport {
  private stopped = false;
  constructor(
    private readonly file: Blob,
    private readonly fail: () => void,
  ) {
    super(file.size, null, true);
  }
  requestDataRange(start: number, end: number) {
    void this.file
      .slice(start, end)
      .arrayBuffer()
      .then((data) => {
        if (!this.stopped) this.onDataRange(start, new Uint8Array(data));
      })
      .catch(() => {
        if (!this.stopped) this.fail();
      });
  }
  abort() {
    this.stopped = true;
  }
}

// Open only a user-supplied Blob. A file: URI from review.py is a hint,
// never permission to read bytes outside the browser's file picker.
export function LocalPdf({
  source,
  jump,
  pick,
}: {
  source: Source;
  jump: { index: number };
  pick: () => void;
}) {
  const [pdf, setPdf] = useState<PDFDocumentProxy>();
  const [error, setError] = useState("");
  useEffect(() => {
    const blob = source.pdf;
    if (!blob) return;
    let stopped = false;
    let task: PDFDocumentLoadingTask | undefined;
    async function open(file: Blob) {
      try {
        const input =
          file.size > 4 * chunk
            ? {
                range: new FileRanges(file, () => {
                  if (stopped) return;
                  stopped = true;
                  setError("原件已移动或读取中断。请重新选择 PDF。");
                  void task?.destroy().catch(() => {});
                }),
                rangeChunkSize: chunk,
                disableStream: true,
                disableAutoFetch: true,
              }
            : { data: new Uint8Array(await file.arrayBuffer()) };
        if (stopped) return;
        task = getDocument({
          ...input,
          useSystemFonts: true,
          useWorkerFetch: false,
          useWasm: false,
        });
        const doc = await task.promise;
        if (!stopped) setPdf(doc);
      } catch (reason) {
        if (!stopped)
          setError(
            reason instanceof Error && reason.name === "PasswordException"
              ? "这份 PDF 有打开密码。请在本机阅读器中核对，或选择一份可直接阅读的原件。"
              : "无法读取这份 PDF。请检查文件是否完整，或换用本地阅读器核对。",
          );
      }
    }
    void open(blob);
    return () => {
      stopped = true;
      void task?.destroy().catch(() => {});
    };
  }, [source.pdf]);
  if (!source.pdf || error) {
    return (
      <div className="paper-grid grid min-h-0 flex-1 place-items-center px-4 text-center text-sm">
        <div className="max-w-xs space-y-3">
          <p role={error ? "alert" : "status"}>
            {error || "请把这份 PDF 拖进来。浏览器需要你选择原件才能在本机读取。"}
          </p>
          <Button variant="outline" size="sm" onClick={pick}>
            {error ? "重新选择原件" : "选择本机 PDF"}
          </Button>
        </div>
      </div>
    );
  }
  if (!pdf)
    return (
      <p className="m-auto text-sm text-muted-foreground" role="status">
        正在打开本机 PDF…
      </p>
    );
  const valid = jump.index >= 0 && jump.index < pdf.numPages;
  return (
    <>
      {!valid && (
        <p className="px-3 py-1.5 text-xs text-destructive" role="alert">
          原件共 {pdf.numPages} 页，未找到第 {jump.index + 1} 页。请核对待核标记。
        </p>
      )}
      <BookReader
        payload={{
          book_slug: "",
          title: source.name,
          total_pages: pdf.numPages,
          page: valid ? jump.index + 1 : 1,
          chapters: [],
        }}
        slices={pdf}
        jump={jump}
      />
    </>
  );
}
