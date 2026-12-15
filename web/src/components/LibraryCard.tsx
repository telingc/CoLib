import { BookOpen } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Progress } from "@/components/ui/progress";
import type { BookSummary, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface LibraryCardProps {
  books: BookSummary[];
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  compact?: boolean;
  onOpenBook?: (bookId: string) => void;
  onIngestChapter?: (bookId: string, chapterNum: number) => void;
}

export function LibraryCard({
  books,
  memberMap,
  isDark,
  compact = false,
  onOpenBook,
  onIngestChapter,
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
          <Badge variant="secondary" className="font-mono text-[10px]">
            {books.length}
          </Badge>
        </CardTitle>
      </CardHeader>

      <CardContent className="divide-y px-0">
        {list.length === 0 ? (
          <div className="px-4 py-4 text-center text-xs text-muted-foreground">
            暂无馆藏书籍
          </div>
        ) : (
          list.map((bk) => {
            const pct = bk.total_chapters
              ? Math.round((bk.done_chapters / bk.total_chapters) * 100)
              : 0;
            return (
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
                    {bk.done_chapters}/{bk.total_chapters}
                  </span>
                </div>
                <Progress value={pct} className="h-1.5" />
                <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
                  <div className="flex items-center gap-1.5">
                    <span className="font-mono">{bk.pages} pp</span>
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
                  </div>
                  <div className="flex items-center gap-1.5">
                    {onOpenBook && (
                      <Button
                        variant="ghost"
                        size="xs"
                        className="h-6 px-2 text-[11px]"
                        onClick={() => onOpenBook(bk.id)}
                      >
                        看原书
                      </Button>
                    )}
                    {onIngestChapter && bk.next_chapter && (
                      <Button
                        variant="outline"
                        size="xs"
                        className="h-6 px-2 text-[11px]"
                        onClick={() =>
                          onIngestChapter(bk.id, bk.next_chapter!.num)
                        }
                      >
                        精读 Ch.{bk.next_chapter.num}
                      </Button>
                    )}
                  </div>
                </div>
              </div>
            );
          })
        )}
      </CardContent>
    </Card>
  );
}
