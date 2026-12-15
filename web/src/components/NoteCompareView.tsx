import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  BookOpen,
  Download,
  ExternalLink,
  FileText,
  Loader2,
  Sparkles,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import type {
  DashboardMember,
  InspectPayload,
  PolishedNoteView,
  RawNoteView,
  RawSourceMeta,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface NoteCompareViewProps {
  payload: InspectPayload;
  isDark: boolean;
  canGoBack: boolean;
  onBack: () => void;
  onSelectRelated?: (path: string) => void;
  onOpenPdf?: (bookSlug: string, page?: number) => void;
  onFetchRaw?: (path: string) => Promise<RawNoteView>;
}

function downloadMarkdownFile(filename: string, content: string) {
  const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename.endsWith(".md") ? filename : `${filename}.md`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function buildPolishedDownloadContent(
  polished: PolishedNoteView,
  rawSources: RawSourceMeta[],
): string {
  const lines = ["---"];
  if (polished.tags?.length) {
    lines.push(`tags: [${polished.tags.join(", ")}]`);
  }
  if (polished.links?.length) {
    lines.push(`links: [${polished.links.join(", ")}]`);
  }
  if (rawSources.length) {
    lines.push("sources:");
    for (const s of rawSources) {
      lines.push(`  - ${s.path}`);
    }
  }
  if (polished.citations?.length) {
    lines.push("citations:");
    for (const c of polished.citations) {
      lines.push(`  - "${c.replace(/"/g, '\\"')}"`);
    }
  }
  if (polished.updated) {
    lines.push(`updated: ${polished.updated}`);
  }
  lines.push("---", "", polished.markdown.trim(), "");
  return lines.join("\n");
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
  onFetchRaw,
}: NoteCompareViewProps) {
  const [activeTab, setActiveTab] = useState<"polished" | "raw">("polished");
  const [rawIdx, setRawIdx] = useState(0);
  const [rawCache, setRawCache] = useState<Record<string, RawNoteView>>({});
  const [rawLoadingPath, setRawLoadingPath] = useState<string | null>(null);
  const [rawError, setRawError] = useState<string | null>(null);

  const memberMap = useMemo(() => {
    const map: Record<string, DashboardMember> = {};
    for (const m of payload.members || []) {
      map[m.id] = m;
    }
    return map;
  }, [payload.members]);

  const polished = payload.polished;

  const rawSources = useMemo<RawSourceMeta[]>(() => {
    if (payload.raw_sources && payload.raw_sources.length > 0) {
      return payload.raw_sources;
    }
    if (payload.raw_notes && payload.raw_notes.length > 0) {
      return payload.raw_notes.map((r) => ({
        path: r.path,
        member_id: r.member_id,
        title: r.title,
        updated: r.updated,
        url: r.url ?? null,
      }));
    }
    return [];
  }, [payload.raw_sources, payload.raw_notes]);

  const preloadedMap = useMemo(() => {
    const map: Record<string, RawNoteView> = {};
    for (const r of payload.raw_notes || []) {
      map[r.path] = r;
    }
    return map;
  }, [payload.raw_notes]);

  const focusKey = polished?.path || rawSources[0]?.path || "";

  useEffect(() => {
    setActiveTab("polished");
    setRawIdx(0);
    setRawError(null);
  }, [focusKey]);

  const activeSource = rawSources[rawIdx] ?? rawSources[0];

  const loadRawSource = useCallback(
    async (path: string) => {
      if (!path) return;
      if (rawCache[path] || preloadedMap[path]) {
        setRawError(null);
        return;
      }
      if (!onFetchRaw) {
        setRawError("当前环境不支持按需拉取原稿");
        return;
      }
      setRawLoadingPath(path);
      setRawError(null);
      try {
        const fetched = await onFetchRaw(path);
        setRawCache((prev) => ({ ...prev, [path]: fetched }));
      } catch (e) {
        setRawError(e instanceof Error ? e.message : String(e));
      } finally {
        setRawLoadingPath((cur) => (cur === path ? null : cur));
      }
    },
    [rawCache, preloadedMap, onFetchRaw],
  );

  // Lazy fetch strictly ONLY when user switches to Raw tab
  useEffect(() => {
    if (activeTab === "raw" && activeSource?.path) {
      void loadRawSource(activeSource.path);
    }
  }, [activeTab, activeSource?.path, loadRawSource]);

  const loadedRaw = activeSource
    ? rawCache[activeSource.path] ?? preloadedMap[activeSource.path]
    : undefined;

  const title = polished?.title || activeSource?.title || "笔记阅读";

  const PolishedPane = (
    <div className="space-y-2.5">
      {polished ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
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
            <div className="flex items-center gap-1">
              {polished.url && (
                <a
                  href={polished.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="inline-flex h-6 items-center gap-1 rounded-md border px-2 text-[11px] text-muted-foreground hover:bg-accent hover:text-accent-foreground"
                >
                  <ExternalLink className="size-3" />
                  GitHub
                </a>
              )}
              <Button
                variant="outline"
                size="xs"
                className="h-6 gap-1 px-2 text-[11px]"
                onClick={() =>
                  downloadMarkdownFile(
                    polished.slug || "wiki-note",
                    buildPolishedDownloadContent(polished, rawSources),
                  )
                }
              >
                <Download className="size-3" />
                下载 .md
              </Button>
            </div>
          </div>

          {polished.tags && polished.tags.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {polished.tags.map((tag) => (
                <Badge
                  key={tag}
                  variant="outline"
                  className="px-1.5 py-0 text-[10px] text-muted-foreground"
                >
                  #{tag}
                </Badge>
              ))}
            </div>
          )}

          <div className="max-h-[460px] overflow-y-auto rounded-lg border bg-card p-3">
            <MarkdownBlock text={polished.markdown} />
          </div>
        </>
      ) : (
        <div className="rounded-lg border py-6 text-center text-xs text-muted-foreground">
          暂无对应的共享 Wiki 概念页
        </div>
      )}
    </div>
  );

  const RawPane = (
    <div className="space-y-2.5">
      {rawSources.length > 1 && (
        <div className="flex flex-wrap gap-1.5">
          {rawSources.map((r, i) => {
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
                {r.updated && <span className="opacity-70">({r.updated.slice(5)})</span>}
              </button>
            );
          })}
        </div>
      )}

      {activeSource ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge variant="outline" className="gap-1 font-mono text-[10px]">
                <FileText className="size-3" />
                {activeSource.path}
              </Badge>
              <Badge variant="secondary" className="font-mono text-[10px]">
                @{activeSource.member_id}
              </Badge>
            </div>
            <div className="flex items-center gap-1">
              {activeSource.url && (
                <a
                  href={activeSource.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="inline-flex h-6 items-center gap-1 rounded-md border px-2 text-[11px] text-muted-foreground hover:bg-accent hover:text-accent-foreground"
                >
                  <ExternalLink className="size-3" />
                  GitHub
                </a>
              )}
              {loadedRaw && (
                <Button
                  variant="outline"
                  size="xs"
                  className="h-6 gap-1 px-2 text-[11px]"
                  onClick={() => {
                    const fname =
                      activeSource.path.split("/").pop() || "raw-note.md";
                    downloadMarkdownFile(fname, loadedRaw.markdown);
                  }}
                >
                  <Download className="size-3" />
                  下载原稿
                </Button>
              )}
            </div>
          </div>

          {rawLoadingPath === activeSource.path && !loadedRaw ? (
            <div className="flex items-center justify-center gap-2 rounded-lg border bg-muted/30 py-10 text-xs text-muted-foreground">
              <Loader2 className="size-3.5 animate-spin" />
              正在按需拉取 @{activeSource.member_id} 的原始笔记…
            </div>
          ) : rawError && !loadedRaw ? (
            <div className="rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-destructive">
              拉取原始笔记失败：{rawError}
            </div>
          ) : loadedRaw ? (
            <div className="max-h-[460px] overflow-y-auto rounded-lg border bg-muted/30 p-3">
              <MarkdownBlock text={loadedRaw.markdown} />
            </div>
          ) : (
            <div className="rounded-lg border py-6 text-center text-xs text-muted-foreground">
              等待加载原稿内容…
            </div>
          )}
        </>
      ) : (
        <div className="rounded-lg border py-6 text-center text-xs text-muted-foreground">
          未关联原始投递笔记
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
        <Tabs
          value={activeTab}
          onValueChange={(v) => setActiveTab(v === "raw" ? "raw" : "polished")}
          className="gap-2.5"
        >
          <TabsList className="grid h-8 w-full grid-cols-2">
            <TabsTrigger value="polished" className="text-xs">
              润色笔记
            </TabsTrigger>
            <TabsTrigger value="raw" className="text-xs">
              原始笔记 ({rawSources.length})
            </TabsTrigger>
          </TabsList>
          <TabsContent value="polished">{PolishedPane}</TabsContent>
          <TabsContent value="raw">{RawPane}</TabsContent>
        </Tabs>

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
