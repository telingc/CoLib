import { BookOpen, Download, Eye } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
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
    <Card className={cn("gap-0 overflow-hidden py-0", compact ? "shadow-none" : "shadow-xs")}>
      <CardHeader className={cn("border-b", compact ? "px-3.5 py-2.5" : "px-5 py-3.5")}>
        <CardTitle className="flex items-center justify-between text-xs font-semibold sm:text-sm">
          <span className="flex items-center gap-1.5">
            <BookOpen className="size-3.5 text-muted-foreground" />
            <span>图书馆</span>
          </span>
        </CardTitle>
      </CardHeader>

      <CardContent className="divide-y px-0">
        {list.length === 0 ? (
          <div className="px-4 py-4 text-center text-xs text-muted-foreground">
            暂无馆藏书籍
          </div>
        ) : (
          list.map((bk) => (
            <div
              key={bk.id}
              className={cn(
                "space-y-1.5",
                compact ? "px-3 py-2.5" : "space-y-2 px-5 py-3.5",
              )}
            >
              <div className="flex items-center justify-between gap-2">
                <span
                  className={cn(
                    "min-w-0 truncate font-medium",
                    compact ? "text-xs" : "text-sm",
                  )}
                >
                  {bk.title}
                </span>
                <span className="shrink-0 font-mono text-[11px] text-muted-foreground tabular-nums">
                  {bk.pages} pp
                </span>
              </div>
              <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
                <div className="flex items-center gap-1.5">
                  {(bk.readers || []).map((rid) => {
                    const rm = memberMap[rid];
                    if (!rm) return null;
                    return (
                      <span
                        key={rid}
                        title={rm.display_name}
                        className="size-2 rounded-full"
                        style={{
                          background: isDark ? rm.dark_color : rm.light_color,
                        }}
                      />
                    );
                  })}
                  {bk.uploader_id && (
                    <span className="font-mono text-[10px]">@{bk.uploader_id}</span>
                  )}
                </div>
                <div className="flex items-center gap-1.5">
                  {onOpenBook && (
                    <Button
                      variant="ghost"
                      size="xs"
                      className="h-6 gap-1 px-2 text-[11px]"
                      onClick={() => onOpenBook(bk.id)}
                    >
                      <Eye className="size-3" />
                      预览
                    </Button>
                  )}
                  {onDownloadBook && (
                    <Button
                      variant="outline"
                      size="xs"
                      className="h-6 gap-1 px-2 text-[11px]"
                      onClick={() => onDownloadBook(bk.id)}
                    >
                      <Download className="size-3" />
                      下载
                    </Button>
                  )}
                </div>
              </div>
            </div>
          ))
        )}
      </CardContent>
    </Card>
  );
}
