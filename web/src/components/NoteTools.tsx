import { useRef, useState } from "react";
import {
  FilePenLine,
  NotebookText,
  ArrowUpRight,
  BookOpen,
  ChevronDown,
  Download,
  Ellipsis,
  Sparkles,
} from "lucide-react";
import { Popover } from "radix-ui";
import { Button } from "@/components/ui/button";
import { memberInk } from "@/lib/memberColors";
import type {
  DashboardMember,
  DashboardGraphNode,
  PolishedNoteView,
  RawSourceMeta,
} from "@/lib/types";
import type { citedBook } from "@/lib/citations";

type Members = Map<string, DashboardMember>;
export type Citation = { text: string; target: ReturnType<typeof citedBook> };
type OpenBook = (id: string, page?: number) => void;

export function SourceChoice({
  sources,
  citedCount,
  active,
  members,
  dark,
  onChange,
}: {
  sources: RawSourceMeta[];
  citedCount: number;
  active: RawSourceMeta;
  members: Members;
  dark: boolean;
  onChange: (path: string) => void;
}) {
  const name = (s: RawSourceMeta) => members.get(s.member_id)?.display_name || s.member_id;
  const multiple = sources.length > 1;
  const roots = new Set(sources.map((s) => s.revision?.root).filter(Boolean));
  const version = (s: RawSourceMeta) =>
    s.revision ? "第 " + s.revision.number + " 版" : roots.has(s.path) ? "首稿" : "";
  const versionLabel = version(active);
  const otherEdition = sources.indexOf(active) >= citedCount;
  const option = (source: RawSourceMeta, i: number) => (
    <option key={source.path} value={source.path}>
      {i + 1}. {name(source)} · {version(source) && version(source) + " · "}
      {source.revision?.revised_on ?? source.updated} {source.title || source.path}
    </option>
  );
  const repeat = sources.some((s) => s.path !== active.path && s.member_id === active.member_id);
  return (
    <label
      className="note-picker ml-auto"
      title={[
        active.title || active.path,
        versionLabel,
        otherEdition && "本页未引用",
        active.revision?.revised_on && "修订于 " + active.revision.revised_on,
      ]
        .filter(Boolean)
        .join(" · ")}
    >
      <span
        className="size-2 shrink-0 rounded-full"
        style={{ background: memberInk(members.get(active.member_id), dark) }}
      />
      <span className="truncate">
        {name(active)}
        {versionLabel
          ? " · " + versionLabel
          : repeat && active.updated
            ? " · " + active.updated
            : ""}
        {otherEdition && " · 未引用"}
      </span>
      {multiple && (
        <>
          <ChevronDown className="size-3 shrink-0" />
          <select
            aria-label="选择原始笔记"
            value={active.path}
            onChange={(e) => onChange(e.currentTarget.value)}
          >
            {sources.slice(0, citedCount).map(option)}
            {sources.length > citedCount && (
              <optgroup label="其他版本（本页未引用）">
                {sources.slice(citedCount).map((s, i) => option(s, i + citedCount))}
              </optgroup>
            )}
          </select>
        </>
      )}
    </label>
  );
}

export function CitationLink({
  citation,
  openBook,
  compact,
}: {
  citation: Citation;
  openBook: OpenBook;
  compact?: boolean;
}) {
  const { text, target } = citation;
  const label = compact ? text.match(/《[^》]+》/)?.[0] || text : text;
  const content = (
    <span className={compact ? "truncate" : "text-left [overflow-wrap:anywhere]"}>{label}</span>
  );
  if (!target)
    return (
      <span className="inline-flex min-w-0 px-2 py-1" title={text}>
        {content}
      </span>
    );
  return (
    <button
      type="button"
      title={text}
      aria-label={"查看教材 " + text}
      className="inline-flex min-w-0 items-center gap-1 rounded-md px-2 py-1.5 hover:bg-muted hover:text-foreground"
      onClick={() => openBook(target.book.id, target.page)}
    >
      {content}
      <ArrowUpRight className="size-3.5 shrink-0" aria-hidden="true" />
    </button>
  );
}

interface NoteMenuProps {
  current: PolishedNoteView | RawSourceMeta | null | undefined;
  polished?: PolishedNoteView | null;
  source?: RawSourceMeta;
  members: Members;
  dark: boolean;
  citations: Citation[];
  related: DashboardGraphNode[];
  openBook: OpenBook;
  onRelated: (node: DashboardGraphNode) => void;
  onAttachContext?: (label: string, text: string) => void;
  onOpenExternal: (url: string) => void;
  manageRaw?: () => void;
  editWiki?: () => void;
  downloadWiki?: () => void;
  downloadRaw?: () => void;
}

export function NoteMenu({
  current,
  polished,
  source,
  members,
  dark,
  citations,
  related,
  openBook,
  onRelated,
  onAttachContext,
  onOpenExternal,
  manageRaw,
  editWiki,
  downloadWiki,
  downloadRaw,
}: NoteMenuProps) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const section = "space-y-2 px-2 py-2.5";
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <Button
          ref={trigger}
          variant="ghost"
          size="icon-sm"
          aria-label="笔记详情与操作"
          title="笔记详情与操作"
          className="text-muted-foreground"
        >
          <Ellipsis className="size-[18px]" />
        </Button>
      </Popover.Trigger>
      {/* A reader opened from a bounty lives in a native top-layer dialog. */}
      {open && (
        <Popover.Portal container={trigger.current?.closest("dialog")}>
          <Popover.Content
            data-note-menu=""
            align="end"
            sideOffset={5}
            collisionPadding={10}
            aria-label="笔记详情"
            className="note-menu z-[100] divide-y overflow-y-auto overscroll-contain rounded-xl border bg-popover p-1.5 text-xs leading-relaxed text-popover-foreground shadow-lg"
          >
            {current && (
              <div className={section}>
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  {(polished?.contributors ?? (source ? [source.member_id] : [])).map((id) => (
                    <span key={id} className="inline-flex min-w-0 items-center gap-1.5">
                      <span
                        className="size-2 shrink-0 rounded-full"
                        style={{ background: memberInk(members.get(id), dark) }}
                      />
                      <span className="truncate">{members.get(id)?.display_name || id}</span>
                    </span>
                  ))}
                  {current.updated && (
                    <time className="ml-auto text-muted-foreground" dateTime={current.updated}>
                      {current.updated}
                    </time>
                  )}
                </div>
                {!!polished?.tags?.length && (
                  <div className="flex flex-wrap gap-x-2 gap-y-1 text-muted-foreground">
                    {polished.tags.map((t) => (
                      <span key={t}>#{t}</span>
                    ))}
                  </div>
                )}
                {[polished, source].map(
                  (file) =>
                    file && (
                      <div className="flex items-center gap-2" key={file.path}>
                        <code className="min-w-0 flex-1 select-text text-[11px] break-all text-muted-foreground">
                          {file.path}
                        </code>
                        {file.url && (
                          <Popover.Close asChild>
                            <Button
                              variant="ghost"
                              size="icon-xs"
                              title="在 GitHub 打开"
                              aria-label={"在 GitHub 打开 " + file.path}
                              onClick={() => onOpenExternal(file.url!)}
                            >
                              <ArrowUpRight />
                            </Button>
                          </Popover.Close>
                        )}
                      </div>
                    ),
                )}
              </div>
            )}
            {citations.length > 0 && (
              <div className="flex flex-col items-start py-1.5">
                {citations.map((c) => (
                  <CitationLink key={c.text} citation={c} openBook={openBook} />
                ))}
              </div>
            )}
            {related.length > 0 && (
              <div className={section}>
                <h3 className="font-medium text-muted-foreground">关联笔记</h3>
                <div className="flex flex-wrap gap-1.5">
                  {related.map((node) => (
                    <Popover.Close asChild key={node.id}>
                      <Button
                        variant="outline"
                        size="xs"
                        className="h-auto min-h-7 max-w-full break-all whitespace-normal"
                        onClick={() => onRelated(node)}
                      >
                        {node.kind === "gap" && <span aria-hidden="true">?</span>}
                        {node.kind === "book" && <BookOpen />}
                        {node.label}
                      </Button>
                    </Popover.Close>
                  ))}
                </div>
              </div>
            )}
            {(manageRaw ||
              editWiki ||
              downloadWiki ||
              downloadRaw ||
              (onAttachContext && current)) && (
              <div className="flex flex-col items-stretch pt-1.5">
                {manageRaw && (
                  <Popover.Close asChild>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="justify-start text-[13px]"
                      onClick={manageRaw}
                    >
                      <NotebookText />
                      管理我的原稿
                    </Button>
                  </Popover.Close>
                )}
                {editWiki && (
                  <Popover.Close asChild>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="justify-start text-[13px]"
                      onClick={editWiki}
                    >
                      <FilePenLine />
                      补充 Wiki
                    </Button>
                  </Popover.Close>
                )}
                {downloadWiki && (
                  <Popover.Close asChild>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="justify-start text-[13px]"
                      onClick={downloadWiki}
                    >
                      <Download />
                      下载润色笔记
                    </Button>
                  </Popover.Close>
                )}
                {downloadRaw && (
                  <Popover.Close asChild>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="justify-start text-[13px]"
                      onClick={downloadRaw}
                    >
                      <Download />
                      下载原稿
                    </Button>
                  </Popover.Close>
                )}
                {onAttachContext && current && (
                  <Popover.Close asChild>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="justify-start text-[13px]"
                      onClick={() =>
                        onAttachContext(
                          current.title,
                          "CoLib 笔记「" + current.title + "」\n" + current.path,
                        )
                      }
                    >
                      <Sparkles />
                      加入 Agent 上下文
                    </Button>
                  </Popover.Close>
                )}
              </div>
            )}
          </Popover.Content>
        </Popover.Portal>
      )}
    </Popover.Root>
  );
}
