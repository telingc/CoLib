import { useMemo, useState } from "react";
import { ArrowLeft, BookOpen, FileText, Sparkles } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import type { DashboardMember, InspectPayload } from "@/lib/types";
import { cn } from "@/lib/utils";

interface NoteCompareViewProps {
  payload: InspectPayload;
  isDark: boolean;
  canGoBack: boolean;
  onBack: () => void;
  onSelectRelated?: (path: string) => void;
  onOpenPdf?: (bookSlug: string, page?: number) => void;
}

function MarkdownBlock({ text }: { text: string }) {
  const blocks = useMemo(() => {
    const out: Array<{ type: "code" | "text"; lang?: string; body: string }> =
      [];
    const lines = text.split(/\r?\n/);
    let inCode = false;
    let codeLang = "";
    let buf: string[] = [];

    for (const line of lines) {
      if (line.trim().startsWith("```")) {
        if (!inCode) {
          if (buf.length) {
            out.push({ type: "text", body: buf.join("\n") });
            buf = [];
          }
          inCode = true;
          codeLang = line.trim().slice(3).trim();
        } else {
          out.push({ type: "code", lang: codeLang, body: buf.join("\n") });
          buf = [];
          inCode = false;
        }
      } else {
        buf.push(line);
      }
    }
    if (buf.length) {
      out.push({ type: inCode ? "code" : "text", lang: codeLang, body: buf.join("\n") });
    }
    return out;
  }, [text]);

  return (
    <div className="space-y-2 text-xs leading-relaxed break-words">
      {blocks.map((blk, bi) => {
        if (blk.type === "code") {
          return (
            <pre
              key={bi}
              className="overflow-x-auto rounded-md border bg-muted/60 p-2 font-mono text-[11px]"
            >
              <code>{blk.body}</code>
            </pre>
          );
        }
        return (
          <div key={bi} className="space-y-1.5">
            {blk.body.split(/\r?\n/).map((line, li) => {
              const t = line.trim();
              if (!t) return null;
              if (t.startsWith("### ")) {
                return (
                  <h4 key={li} className="pt-1 text-xs font-semibold">
                    {t.slice(4)}
                  </h4>
                );
              }
              if (t.startsWith("## ")) {
                return (
                  <h3 key={li} className="pt-1.5 text-xs font-semibold text-foreground">
                    {t.slice(3)}
                  </h3>
                );
              }
              if (t.startsWith("# ")) {
                return (
                  <h2 key={li} className="text-sm font-semibold">
                    {t.slice(2)}
                  </h2>
                );
              }
              if (t.startsWith("> ")) {
                return (
                  <blockquote
                    key={li}
                    className="border-l-2 border-border pl-2.5 text-muted-foreground"
                  >
                    {t.slice(2)}
                  </blockquote>
                );
              }
              if (t.startsWith("- ")) {
                return (
                  <div key={li} className="flex gap-1.5 pl-1">
                    <span className="text-muted-foreground">•</span>
                    <span className="min-w-0 flex-1">{t.slice(2)}</span>
                  </div>
                );
              }
              return (
                <p key={li} className="whitespace-pre-wrap">
                  {line}
                </p>
              );
            })}
          </div>
        );
      })}
    </div>
  );
}

export function NoteCompareView({
  payload,
  isDark,
  canGoBack,
  onBack,
  onSelectRelated,
  onOpenPdf,
}: NoteCompareViewProps) {
  const [rawIdx, setRawIdx] = useState(0);

  const memberMap = useMemo(() => {
    const map: Record<string, DashboardMember> = {};
    for (const m of payload.members || []) {
      map[m.id] = m;
    }
    return map;
  }, [payload.members]);

  const polished = payload.polished;
  const raws = payload.raw_notes || [];
  const activeRaw = raws[rawIdx] ?? raws[0];

  const title = polished?.title || activeRaw?.title || "笔记对照";

  const PolishedPane = (
    <div className="space-y-2.5">
      {polished ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-1.5">
            <Badge variant="secondary" className="gap-1 font-mono text-[10px]">
              <Sparkles className="size-3" />
              {polished.path}
            </Badge>
            {polished.citation && (
              <Badge variant="outline" className="font-mono text-[10px]">
                {polished.citation}
              </Badge>
            )}
          </div>
          <div className="max-h-[420px] overflow-y-auto rounded-lg border bg-card p-3">
            <MarkdownBlock text={polished.markdown} />
          </div>
        </>
      ) : (
        <div className="rounded-lg border py-6 text-center text-xs text-muted-foreground">
          暂无对应的润色 Wiki 页面
        </div>
      )}
    </div>
  );

  const RawPane = (
    <div className="space-y-2.5">
      {raws.length > 1 && (
        <div className="flex flex-wrap gap-1.5">
          {raws.map((r, i) => {
            const m = memberMap[r.member_id];
            const col = m ? (isDark ? m.dark_color : m.light_color) : "#888";
            return (
              <button
                key={r.path}
                type="button"
                onClick={() => setRawIdx(i)}
                className={cn(
                  "inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px]",
                  i === rawIdx
                    ? "border-primary bg-primary text-primary-foreground"
                    : "border-border bg-secondary/70",
                )}
              >
                <span
                  className="size-2 rounded-full"
                  style={{ background: col }}
                />
                <span>@{r.member_id}</span>
              </button>
            );
          })}
        </div>
      )}

      {activeRaw ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-1.5">
            <Badge variant="outline" className="gap-1 font-mono text-[10px]">
              <FileText className="size-3" />
              {activeRaw.path}
            </Badge>
            <Badge variant="secondary" className="font-mono text-[10px]">
              @{activeRaw.member_id}
            </Badge>
          </div>
          <div className="max-h-[420px] overflow-y-auto rounded-lg border bg-muted/30 p-3">
            <MarkdownBlock text={activeRaw.markdown} />
          </div>
        </>
      ) : (
        <div className="rounded-lg border py-6 text-center text-xs text-muted-foreground">
          未找到关联的原始笔记
        </div>
      )}
    </div>
  );

  return (
    <Card className="mx-auto w-full max-w-4xl gap-0 overflow-hidden py-0 shadow-xs">
      <CardHeader className="border-b px-3.5 py-2.5">
        <CardTitle className="flex items-center justify-between gap-2 text-xs font-semibold sm:text-sm">
          <div className="flex min-w-0 items-center gap-2">
            {canGoBack && (
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label="返回看板"
                onClick={onBack}
              >
                <ArrowLeft className="size-3.5" />
              </Button>
            )}
            <span className="truncate">{title}</span>
          </div>
          <div className="flex shrink-0 items-center gap-1">
            {(polished?.contributors || []).map((cid) => {
              const m = memberMap[cid];
              if (!m) return null;
              return (
                <Badge
                  key={cid}
                  variant="secondary"
                  className="gap-1 px-1.5 py-0 text-[10px]"
                >
                  <span
                    className="size-2 rounded-full"
                    style={{
                      background: isDark ? m.dark_color : m.light_color,
                    }}
                  />
                  {m.display_name}
                </Badge>
              );
            })}
          </div>
        </CardTitle>
      </CardHeader>

      <CardContent className="space-y-3 p-3.5">
        {/* Narrow sidebar (<640px): Tabs switching Raw vs Polished */}
        <div className="sm:hidden">
          <Tabs defaultValue="compare-raw" className="gap-2.5">
            <TabsList className="grid h-8 w-full grid-cols-2">
              <TabsTrigger value="compare-raw" className="text-xs">
                原始笔记 ({raws.length})
              </TabsTrigger>
              <TabsTrigger value="compare-polished" className="text-xs">
                润色后 Wiki
              </TabsTrigger>
            </TabsList>
            <TabsContent value="compare-raw">{RawPane}</TabsContent>
            <TabsContent value="compare-polished">{PolishedPane}</TabsContent>
          </Tabs>
        </div>

        {/* Wide sidebar (>=640px): Side-by-side comparison */}
        <div className="hidden gap-4 sm:grid sm:grid-cols-2">
          <div className="space-y-1.5">
            <div className="text-xs font-semibold text-muted-foreground">
              原始投稿（成员原稿）
            </div>
            {RawPane}
          </div>
          <div className="space-y-1.5">
            <div className="text-xs font-semibold text-muted-foreground">
              润色后共享 Wiki
            </div>
            {PolishedPane}
          </div>
        </div>

        {payload.related && payload.related.length > 0 && (
          <>
            <Separator />
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-[11px] text-muted-foreground">关联：</span>
              {payload.related.map((node) => {
                if (node.kind === "book" && onOpenPdf) {
                  const pMatch = polished?.citation?.match(/p\.(\d+)/i);
                  const citedPage = pMatch ? Number.parseInt(pMatch[1], 10) : undefined;
                  return (
                    <Button
                      key={node.id}
                      variant="secondary"
                      size="xs"
                      className="h-6 gap-1 px-2 text-[11px]"
                      onClick={() =>
                        onOpenPdf(node.id.replace(/^book:/, ""), citedPage)
                      }
                    >
                      <BookOpen className="size-3" />
                      {node.label}
                      {citedPage ? ` p.${citedPage}` : ""}
                    </Button>
                  );
                }
                return (
                  <Button
                    key={node.id}
                    variant="outline"
                    size="xs"
                    className="h-6 px-2 text-[11px]"
                    disabled={!(onSelectRelated && node.kind === "concept" && node.path)}
                    onClick={() => {
                      if (onSelectRelated && node.kind === "concept" && node.path) {
                        onSelectRelated(node.path);
                      }
                    }}
                  >
                    {node.label}
                  </Button>
                );
              })}
            </div>
          </>
        )}
      </CardContent>
    </Card>
  );
}
