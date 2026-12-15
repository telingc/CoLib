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
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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
  onOpenExternal?: (url: string) => void;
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

export function NoteCompareView({
  payload,
  isDark,
  canGoBack,
  onBack,
  onSelectRelated,
  onOpenPdf,
  onFetchRaw,
  onOpenExternal,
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

  const loadedRaw: RawNoteView | undefined = activeSource
    ? rawCache[activeSource.path] ?? preloadedMap[activeSource.path]
    : undefined;

  const title = polished?.title || activeSource?.title || "笔记对照";

  const handleOpenGitHub = (url: string) => {
    if (onOpenExternal) {
      onOpenExternal(url);
    } else {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  };

  const PolishedPane = (
    <div className="space-y-3">
      {polished ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge
                variant="secondary"
                className="gap-1 px-2 py-0.5 font-mono text-[10px]"
              >
                <Sparkles className="size-3" />
                {polished.path}
              </Badge>
              {(polished.citations?.[0] || polished.citation) && (
                <span className="font-mono text-[11px] text-muted-foreground">
                  {polished.citations?.[0] || polished.citation}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1">
              {polished.url && (
                <Button
                  variant="ghost"
                  size="xs"
                  className="h-7 gap-1 px-2 text-[11px] text-muted-foreground"
                  onClick={() => handleOpenGitHub(polished.url!)}
                >
                  <ExternalLink className="size-3" />
                  GitHub
                </Button>
              )}
              <Button
                variant="secondary"
                size="xs"
                className="h-7 gap-1 px-2 text-[11px]"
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
            <div className="flex flex-wrap gap-1.5">
              {polished.tags.map((tag) => (
                <Badge
                  key={tag}
                  variant="secondary"
                  className="bg-muted/70 px-2 py-0.5 text-[10px] font-normal text-muted-foreground"
                >
                  #{tag}
                </Badge>
              ))}
            </div>
          )}

          <div className="max-h-[540px] overflow-y-auto rounded-xl bg-card/60 p-4">
            <MarkdownRenderer
              markdown={polished.markdown}
              onSelectWikiSlug={
                onSelectRelated
                  ? (slug) => onSelectRelated(`wiki/${slug}.md`)
                  : undefined
              }
              onOpenExternal={onOpenExternal}
            />
          </div>
        </>
      ) : (
        <div className="rounded-xl bg-card/45 py-8 text-center text-xs text-muted-foreground">
          暂无对应的共享 Wiki 概念页
        </div>
      )}
    </div>
  );

  const RawPane = (
    <div className="space-y-3">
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
                  "inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors",
                  i === rawIdx
                    ? "bg-primary text-primary-foreground"
                    : "bg-muted/70 text-foreground/85 hover:bg-muted",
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
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge
                variant="secondary"
                className="gap-1 px-2 py-0.5 font-mono text-[10px]"
              >
                <FileText className="size-3" />
                {activeSource.path}
              </Badge>
              <Badge variant="secondary" className="font-mono text-[10px]">
                @{activeSource.member_id}
              </Badge>
            </div>
            <div className="flex items-center gap-1">
              {activeSource.url && (
                <Button
                  variant="ghost"
                  size="xs"
                  className="h-7 gap-1 px-2 text-[11px] text-muted-foreground"
                  onClick={() => handleOpenGitHub(activeSource.url!)}
                >
                  <ExternalLink className="size-3" />
                  GitHub
                </Button>
              )}
              {loadedRaw && (
                <Button
                  variant="secondary"
                  size="xs"
                  className="h-7 gap-1 px-2 text-[11px]"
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
            <div className="flex items-center justify-center gap-2 rounded-xl bg-card/50 py-10 text-xs text-muted-foreground">
              <Loader2 className="size-3.5 animate-spin" />
              正在按需拉取 @{activeSource.member_id} 的原始笔记…
            </div>
          ) : rawError && !loadedRaw ? (
            <div className="rounded-xl bg-destructive/10 p-3.5 text-xs text-destructive">
              拉取原始笔记失败：{rawError}
            </div>
          ) : loadedRaw ? (
            <div className="max-h-[540px] overflow-y-auto rounded-xl bg-card/60 p-4">
              <MarkdownRenderer
                markdown={loadedRaw.markdown}
                onSelectWikiSlug={
                  onSelectRelated
                    ? (slug) => onSelectRelated(`wiki/${slug}.md`)
                    : undefined
                }
                onOpenExternal={onOpenExternal}
              />
            </div>
          ) : (
            <div className="rounded-xl bg-card/45 py-8 text-center text-xs text-muted-foreground">
              等待加载原稿内容…
            </div>
          )}
        </>
      ) : (
        <div className="rounded-xl bg-card/45 py-8 text-center text-xs text-muted-foreground">
          未关联原始投递笔记
        </div>
      )}
    </div>
  );

  return (
    <div className="mx-auto w-full max-w-4xl space-y-3">
      {/* Borderless header */}
      <div className="flex flex-wrap items-center justify-between gap-2 px-0.5">
        <div className="flex min-w-0 items-center gap-2">
          {canGoBack && (
            <Button
              variant="ghost"
              size="xs"
              className="h-7 gap-1 px-2 text-xs text-muted-foreground hover:text-foreground"
              aria-label="返回"
              onClick={onBack}
            >
              <ArrowLeft className="size-3.5" />
              <span>返回</span>
            </Button>
          )}
          <h1 className="truncate text-sm font-semibold tracking-tight sm:text-base">
            {title}
          </h1>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {(polished?.contributors || []).map((cid) => {
            const m = memberMap[cid];
            if (!m) return null;
            return (
              <Badge
                key={cid}
                variant="secondary"
                className="gap-1.5 px-2 py-0.5 text-[11px] font-medium"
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
      </div>

      {/* Borderless Tabs */}
      <Tabs
        value={activeTab}
        onValueChange={(v) => setActiveTab(v === "raw" ? "raw" : "polished")}
        className="gap-3"
      >
        <TabsList className="grid h-9 w-full grid-cols-2 rounded-xl bg-muted/65 p-1">
          <TabsTrigger value="polished" className="rounded-lg text-xs">
            润色笔记
          </TabsTrigger>
          <TabsTrigger value="raw" className="rounded-lg text-xs">
            原始笔记 ({rawSources.length})
          </TabsTrigger>
        </TabsList>
        <TabsContent value="polished">{PolishedPane}</TabsContent>
        <TabsContent value="raw">{RawPane}</TabsContent>
      </Tabs>

      {/* Borderless related chips */}
      {payload.related && payload.related.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 rounded-xl bg-card/45 px-3 py-2.5">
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
                variant="ghost"
                size="xs"
                className="h-6 bg-muted/60 px-2 text-[11px] hover:bg-muted"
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
      )}
    </div>
  );
}
