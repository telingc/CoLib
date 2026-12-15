import { Download, Eye } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { BookSummary, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface LibraryCardProps {
  books: BookSummary[];
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  compact?: boolean;
  onOpenBook?: (bookId: string) => void;
  onDownloadBook?: (bookId: string) => void;
}

export function LibraryCard({
  books,
  memberMap,
  isDark,
  compact = false,
  onOpenBook,
  onDownloadBook,
}: LibraryCardProps) {
  const list = compact ? books.slice(0, 4) : books;

  return (
    <section aria-label="馆藏书籍" className="space-y-2">
      {list.length === 0 ? (
        <div className="rounded-xl bg-card/45 px-4 py-5 text-center text-xs text-muted-foreground">
          暂无馆藏书籍
        </div>
      ) : (
        list.map((bk) => {
          const uploader = bk.uploader_id ? memberMap[bk.uploader_id] : undefined;
          const uploaderColor = uploader
            ? isDark
              ? uploader.dark_color
              : uploader.light_color
            : undefined;

          return (
            <div
              key={bk.id}
              className={cn(
                "rounded-xl bg-card/55 transition-colors hover:bg-card/85",
                compact ? "space-y-2 px-3.5 py-3" : "space-y-2.5 px-4 py-3.5",
              )}
            >
              <div className="flex items-start justify-between gap-2.5">
                <span className="min-w-0 flex-1 line-clamp-2 text-[14px] font-semibold leading-snug text-foreground">
                  {bk.title}
                </span>
                <span className="mt-0.5 shrink-0 font-mono text-[11px] text-muted-foreground tabular-nums">
                  {bk.pages} pp
                </span>
              </div>

              <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                <div className="flex min-w-0 items-center gap-2">
                  {bk.uploader_id && (
                    <span className="inline-flex items-center gap-1.5 font-medium text-foreground/85">
                      {uploaderColor && (
                        <span
                          className="size-2.5 shrink-0 rounded-full"
                          style={{ background: uploaderColor }}
                        />
                      )}
                      <span>{uploader ? uploader.display_name : bk.uploader_id}</span>
                    </span>
                  )}
                  {(bk.readers || []).length > 0 && (
                    <div className="flex items-center gap-1 pl-0.5">
                      {bk.readers
                        .filter((rid) => rid !== bk.uploader_id)
                        .map((rid) => {
                          const rm = memberMap[rid];
                          if (!rm) return null;
                          return (
                            <span
                              key={rid}
                              title={`共读：${rm.display_name}`}
                              className="size-2 rounded-full opacity-80"
                              style={{
                                background: isDark ? rm.dark_color : rm.light_color,
                              }}
                            />
                          );
                        })}
                    </div>
                  )}
                </div>

                <div className="flex shrink-0 items-center gap-1">
                  {onOpenBook && (
                    <Button
                      variant="ghost"
                      size="xs"
                      className="h-7 gap-1 px-2 text-xs"
                      onClick={() => onOpenBook(bk.id)}
                    >
                      <Eye className="size-3.5" />
                      预览
                    </Button>
                  )}
                  {onDownloadBook && (
                    <Button
                      variant="secondary"
                      size="xs"
                      className="h-7 gap-1 px-2 text-xs"
                      onClick={() => onDownloadBook(bk.id)}
                    >
                      <Download className="size-3.5" />
                      下载
                    </Button>
                  )}
                </div>
              </div>
            </div>
          );
        })
      )}
    </section>
  );
}
