import { useLayoutEffect, useRef, useState } from "react";
import {
  ArrowRight,
  Bookmark,
  BookOpen,
  NotebookText,
  FileText,
  Files,
  Download,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { formats, useShelf, type LibraryProps, type Volume } from "@/lib/library";
import { cn } from "@/lib/utils";
import "./library.css";

const typeIcons = { book: BookOpen, lecture: NotebookText, paper: FileText, other: Files };

interface ListActions {
  onOpenBook?: (id: string, page?: number) => void;
  onDownloadBook?: (id: string) => void;
}

export function VolumeList({
  items,
  onOpenBook,
  onDownloadBook,
  detailed,
}: ListActions & {
  items: Volume[];
  detailed?: boolean;
}) {
  return (
    <ul
      className={cn(
        "volume-list min-w-0",
        detailed ? "panel-surface rounded-xl border" : "volume-preview",
      )}
    >
      {items.map(({ book, uploader, format, page }) => {
        const Icon = typeIcons[format];
        const progress = page ? "续读第 " + page + " 页" : "";
        const name =
          (page ? "续读" : "预览") + "《" + book.title + "》" + (page ? "第 " + page + " 页" : "");
        const cover = (
          <>
            <Icon
              className="volume-icon size-[18px] shrink-0 text-muted-foreground"
              aria-hidden="true"
              strokeWidth={1.6}
            />
            <span className="min-w-0 flex-1 space-y-1 text-left">
              <span
                className={cn(
                  "block text-sm font-medium leading-snug",
                  detailed ? "line-clamp-2 [overflow-wrap:anywhere]" : "truncate",
                )}
              >
                {book.title}
              </span>
              {detailed && (
                <span className="flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs leading-relaxed text-muted-foreground">
                  <span>{formats[format]}</span>
                  {book.pages > 0 && (
                    <>
                      <span aria-hidden="true">·</span>
                      <span className="tabular-nums">{book.pages} 页</span>
                    </>
                  )}
                  {uploader && (
                    <>
                      <span aria-hidden="true">·</span>
                      <span className="max-w-28 truncate" title={uploader + " 上传"}>
                        {uploader}
                      </span>
                    </>
                  )}
                  {page && (
                    <span
                      className="inline-flex items-center gap-0.5 font-medium text-foreground/85"
                      title={progress}
                    >
                      <Bookmark className="size-3" aria-hidden="true" />
                      续读 {page}/{book.pages}
                    </span>
                  )}
                </span>
              )}
            </span>
            {!detailed && page && (
              <span
                className="volume-resume inline-flex shrink-0 items-center gap-1 text-xs text-muted-foreground"
                title={progress}
              >
                <Bookmark className="size-3.5" aria-hidden="true" />
                <span>续读</span>
              </span>
            )}
            {detailed && book.updated && (
              <time
                className="volume-date shrink-0 text-[11px] tabular-nums text-muted-foreground"
                dateTime={book.updated}
                title="编目更新"
              >
                {book.updated.slice(0, 10)}
              </time>
            )}
          </>
        );
        return (
          <li key={book.id} className="volume-entry">
            {onOpenBook ? (
              <button
                type="button"
                data-volume={book.id}
                className="volume-hit"
                aria-label={name}
                title={name}
                onClick={() => onOpenBook(book.id, page)}
              >
                {cover}
              </button>
            ) : (
              <div title={book.title} className="volume-hit">
                {cover}
              </div>
            )}
            {onDownloadBook && (
              <Button
                variant="ghost"
                size="icon-sm"
                className="mr-2 shrink-0 text-muted-foreground sm:mr-3"
                aria-label={"下载《" + book.title + "》"}
                title={"下载《" + book.title + "》"}
                onClick={() => onDownloadBook(book.id)}
              >
                <Download className="size-3.5" />
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

export function LibraryCard(
  props: LibraryProps & ListActions & { onBrowse: () => void; fill?: boolean },
) {
  const shelf = useRef<HTMLDivElement>(null);
  const [slots, setSlots] = useState(3);
  const hasBooks = props.books.length > 0;
  useLayoutEffect(() => {
    const el = shelf.current;
    if (!props.fill || !el || typeof ResizeObserver === "undefined") return;
    // The desktop shelf is size-contained, so adding rows never changes
    // the measurement. Reserve the bottom action in every viewport.
    const fit = () => {
      // Measure the list's actual grid track, excluding the reserved footer.
      const free = el.querySelector<HTMLElement>(".volume-preview")?.clientHeight ?? 0;
      const filling = getComputedStyle(el).contain.includes("size");
      setSlots(filling ? Math.max(1, Math.min(12, Math.floor(free / 50))) : 3);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    return () => observer.disconnect();
  }, [props.fill, hasBooks]);
  const items = useShelf(props, props.fill ? slots : 3);
  return (
    <section aria-label="馆藏书籍" className="library-overview min-w-0 space-y-2">
      <header className="flex items-center justify-between">
        <h2 className="text-sm font-semibold">图书馆</h2>
        {props.uploadAction}
      </header>
      {items.length === 0 ? (
        <div className="shelf-empty panel-surface flex flex-col items-center justify-center gap-2 rounded-xl border px-4 py-6 text-center text-xs text-muted-foreground">
          <BookOpen aria-hidden="true" className="size-4 opacity-70" />
          暂无馆藏书籍
        </div>
      ) : (
        <div
          ref={shelf}
          className="shelf-preview panel-surface min-w-0 overflow-hidden rounded-xl border"
        >
          <VolumeList
            items={items}
            onOpenBook={props.onOpenBook}
            onDownloadBook={props.onDownloadBook}
          />
          <Button
            variant="ghost"
            className="h-10 w-full gap-1.5 rounded-none border-t border-t-[var(--surface-border)] bg-muted/20 text-[13px] font-medium text-muted-foreground hover:bg-muted/70 hover:text-foreground focus-visible:ring-inset"
            data-library-launcher=""
            onClick={props.onBrowse}
          >
            更多书籍
            <ArrowRight className="size-3.5" />
          </Button>
        </div>
      )}
    </section>
  );
}
