import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, Bookmark, ChevronDown } from "lucide-react";
import { Button } from "./ui/button";
import { CollectionPager, CollectionSearch, useCollectionPage } from "./CollectionControls";
import { VolumeList } from "./LibraryCard";
import { formats, readingOrder, useShelf, type Format, type LibraryProps } from "@/lib/library";
import { cn, normalizeSearch } from "@/lib/utils";

type Filter = "all" | "reading" | Format;
type Sort = "new" | "name" | "pages";
const pageSize = 10;
const labels = { all: "全部", reading: "最近阅读", ...formats };
const synonyms = { book: "教材", lecture: "课件", other: "", paper: "" };

interface LibraryViewProps extends LibraryProps {
  initialQuery?: string;
  onBack: () => void;
  renderReader?: (id: string, page: number | undefined, close: () => void) => ReactNode;
}

export function LibraryFullView(props: LibraryViewProps) {
  const { onBack, renderReader, onDownloadBook } = props;
  const items = useShelf(props);
  const [query, setQuery] = useState(props.initialQuery ?? "");
  const [author, setAuthor] = useState("");
  const [format, setFormat] = useState<Filter>("all");
  const [sort, setSort] = useState<Sort>("new");
  const [reading, setReading] = useState<{ id: string; page?: number }>();
  const search = useRef<HTMLInputElement>(null);
  const restore = useRef<{ id: string; y: number } | undefined>(undefined);
  const onlyHistory = format === "reading";
  const catalog = useMemo(() => {
    const collator = new Intl.Collator("zh-Hans-CN", { numeric: true, sensitivity: "base" });
    const byName = (a: (typeof items)[number], b: (typeof items)[number]) =>
      collator.compare(a.book.title, b.book.title);
    const list = [...items].sort((a, b) => {
      if (onlyHistory) return readingOrder(a, b);
      if (sort === "pages") return b.book.pages - a.book.pages || byName(a, b);
      if (sort === "name") return byName(a, b);
      return (b.book.updated || "").localeCompare(a.book.updated || "") || byName(a, b);
    });
    const authors = new Map<string, string>();
    const available = new Set<Filter>(["all"]);
    const rows = list.map((item) => {
      const { book, uploader, format, page } = item;
      if (book.uploader_id) authors.set(book.uploader_id, uploader);
      available.add(format);
      if (page) available.add("reading");
      return {
        item,
        search: normalizeSearch(
          [
            book.title,
            book.id,
            uploader,
            "@" + book.uploader_id,
            book.kind,
            formats[format],
            synonyms[format],
          ].join(" "),
        ),
      };
    });
    return { rows, authors: [...authors].sort((a, b) => collator.compare(a[1], b[1])), available };
  }, [items, sort, onlyHistory]);
  const matches = useMemo(() => {
    const tokens = normalizeSearch(query).split(/\s+/).filter(Boolean);
    return catalog.rows
      .filter(
        ({ item, search }) =>
          (format === "all" || (format === "reading" ? item.page : item.format === format)) &&
          (!author || item.book.uploader_id === author) &&
          tokens.every((token) => search.includes(token)),
      )
      .map((row) => row.item);
  }, [catalog, query, author, format]);

  const { results, visible, reset: firstPage, pager } = useCollectionPage(matches, pageSize);
  const filtered = !!(query || author || format !== "all");
  // Only the wide board scrolls its right-hand column independently.
  const scrollingPane = () => {
    const pane = document.querySelector<HTMLElement>('[data-collection-pane="library"]');
    return pane && getComputedStyle(pane).overflowY === "auto" ? pane : null;
  };
  const openBook = (id: string, page?: number) => {
    restore.current = { id, y: scrollingPane()?.scrollTop ?? window.scrollY };
    setReading({ id, page });
  };
  function reset() {
    setQuery("");
    setAuthor("");
    setFormat("all");
    firstPage();
    search.current?.focus({ preventScroll: true });
  }

  useLayoutEffect(() => {
    const pane = scrollingPane();
    const scroll = (y: number) => {
      if (pane) pane.scrollTop = y;
      else window.scrollTo(0, y);
    };
    if (!reading && restore.current) {
      const { id, y } = restore.current;
      restore.current = undefined;
      scroll(y);
      const target = Array.from(
        document.querySelectorAll<HTMLButtonElement>("button[data-volume]"),
      ).find((b) => b.dataset.volume === id);
      (target ?? search.current)?.focus({ preventScroll: true });
    } else {
      scroll(0);
    }
  }, [reading]);

  useEffect(() => {
    const keyboard = (event: KeyboardEvent) => {
      if (
        document.querySelector("[data-collection-pane][hidden]") ||
        event.defaultPrevented ||
        event.isComposing ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        document.querySelector("dialog[open]")
      )
        return;
      if (event.key === "Escape") {
        event.preventDefault();
        if (reading) setReading(undefined);
        else if (query) {
          setQuery("");
          firstPage();
        } else if (filtered) reset();
        else onBack();
      }
    };
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  }, [reading, query, filtered, onBack]);

  if (reading && renderReader) {
    return (
      <main aria-label="馆藏阅读器" className="min-h-screen bg-background p-2.5 sm:p-4">
        {renderReader(reading.id, reading.page, () => setReading(undefined))}
      </main>
    );
  }
  return (
    <main
      aria-label="全部书籍"
      className="library-full mx-auto min-h-screen space-y-3 px-3 pt-3 pb-6 sm:space-y-5 sm:px-6 sm:pt-7"
    >
      <header className="flex flex-wrap items-center gap-2 sm:gap-3">
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="返回看板"
          title="返回看板"
          onClick={onBack}
        >
          <ArrowLeft />
        </Button>
        <h1 className="text-lg font-semibold tracking-tight sm:text-xl">图书馆</h1>
        {props.uploadAction ?? (
          <span className="text-xs tabular-nums text-muted-foreground">{items.length} 本馆藏</span>
        )}
        <CollectionSearch
          input={search}
          noun="馆藏"
          placeholder="查找书名、编号或上传者"
          query={query}
          onChange={(value) => {
            setQuery(value);
            firstPage();
          }}
          onEnter={() => {
            if (matches.length === 1 && renderReader) openBook(matches[0].book.id, matches[0].page);
          }}
        />
      </header>
      <div className="flex flex-wrap items-center gap-2">
        <div
          className="mr-auto flex flex-wrap items-center gap-1"
          role="group"
          aria-label="资料分类"
        >
          {(Object.keys(labels) as Filter[])
            .filter((key) => catalog.available.has(key))
            .map((key) => (
              <button
                key={key}
                type="button"
                aria-pressed={format === key}
                onClick={() => {
                  setFormat(key);
                  firstPage();
                }}
                className={cn(
                  "inline-flex h-8 items-center justify-center gap-1 rounded-lg px-2.5 text-xs font-medium",
                  format === key
                    ? "bg-primary text-primary-foreground"
                    : "text-muted-foreground hover:bg-muted hover:text-foreground",
                )}
              >
                {key === "reading" && <Bookmark className="size-3.5" />}
                {labels[key]}
              </button>
            ))}
        </div>
        <div className="flex w-full min-w-0 flex-wrap items-center gap-2 sm:w-auto">
          {catalog.authors.length > 1 && (
            <span className="library-select max-w-[48%] max-sm:flex-1">
              <select
                aria-label="按上传者筛选"
                value={author}
                onChange={(e) => {
                  setAuthor(e.target.value);
                  firstPage();
                }}
              >
                <option value="">全部上传者</option>
                {catalog.authors.map(([id, name]) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
              <ChevronDown />
            </span>
          )}
          {format !== "reading" && (
            <span className="library-select max-sm:flex-1">
              <select
                aria-label="馆藏排序"
                value={sort}
                onChange={(e) => {
                  setSort(e.target.value as Sort);
                  firstPage();
                }}
              >
                <option value="new">最新入库</option>
                <option value="name">书名顺序</option>
                <option value="pages">页数从多到少</option>
              </select>
              <ChevronDown />
            </span>
          )}
        </div>
      </div>
      <section
        aria-label="馆藏结果"
        className="scroll-mt-3 space-y-3 outline-none"
        tabIndex={-1}
        ref={results}
      >
        {filtered && (
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span role="status">{matches.length} 条结果</span>
            <Button size="xs" variant="ghost" onClick={reset}>
              清除筛选
            </Button>
          </div>
        )}
        {visible.length ? (
          <VolumeList
            items={visible}
            onOpenBook={renderReader ? openBook : undefined}
            onDownloadBook={onDownloadBook}
            detailed
          />
        ) : (
          <div className="rounded-xl border border-dashed px-4 py-12 text-center text-sm text-muted-foreground">
            {filtered ? "没有匹配的馆藏，试试另一组关键词或分类。" : "暂无馆藏书籍"}
          </div>
        )}
        <CollectionPager {...pager} noun="书籍" />
      </section>
    </main>
  );
}
