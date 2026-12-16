import { useEffect, useRef, useState, type RefObject } from "react";
import { ChevronLeft, ChevronRight, Search, X } from "lucide-react";
import { Button } from "./ui/button";

// Keep the result count and scroll destination in one place. Only the current
// slice mounts its cover art, even when the filtered set has thousands of rows.
export function useCollectionPage<T>(matches: T[], pageSize: number) {
  const [index, setIndex] = useState(0);
  const results = useRef<HTMLElement>(null);
  const pages = Math.max(1, Math.ceil(matches.length / pageSize));
  const current = Math.min(index, pages - 1);
  const visible = matches.slice(current * pageSize, (current + 1) * pageSize);

  function move(next: number) {
    if (!Number.isInteger(next)) return;
    setIndex(Math.min(pages - 1, Math.max(0, next)));
    results.current?.focus({ preventScroll: true });
    results.current?.scrollIntoView({ block: "start" });
  }
  return { results, visible, reset: () => setIndex(0), pager: { pages, current, move } };
}

export function CollectionPager({
  pages,
  current,
  move,
  noun,
}: {
  pages: number;
  current: number;
  move: (page: number) => void;
  noun: "书籍" | "悬赏";
}) {
  const [editing, setEditing] = useState(false);
  if (pages < 2) return null;
  const label = "第 " + (current + 1) + " / " + pages + " 页";
  return (
    <nav
      aria-label={noun + "分页"}
      className="flex items-center justify-between gap-1 text-xs tabular-nums"
    >
      <Button
        size="sm"
        variant="outline"
        aria-label={"上一组" + noun}
        onClick={() => move(current - 1)}
        disabled={current === 0}
      >
        <ChevronLeft />
        上一页
      </Button>
      <div aria-live="polite" className="min-w-0 text-center text-muted-foreground">
        {editing ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const input = e.currentTarget.elements.namedItem("page") as HTMLInputElement;
              setEditing(false);
              move(input.valueAsNumber - 1);
            }}
          >
            <input
              type="number"
              name="page"
              required
              min={1}
              max={pages}
              defaultValue={current + 1}
              className="w-14 rounded border bg-background py-1 text-center text-foreground"
              aria-label="输入页码"
              autoFocus
              onFocus={(e) => e.currentTarget.select()}
              onBlur={() => setEditing(false)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  setEditing(false);
                }
              }}
            />
          </form>
        ) : pages <= 4 ? (
          label
        ) : (
          <button
            className="min-h-8 rounded-md px-1 underline decoration-dotted underline-offset-4 hover:bg-muted"
            title="跳转到指定页"
            type="button"
            onClick={() => setEditing(true)}
          >
            {label}
          </button>
        )}
      </div>
      <Button
        size="sm"
        variant="outline"
        aria-label={"下一组" + noun}
        onClick={() => move(current + 1)}
        disabled={current + 1 === pages}
      >
        下一页
        <ChevronRight />
      </Button>
    </nav>
  );
}

export function CollectionSearch({
  input,
  noun,
  placeholder,
  query,
  onChange,
  onEnter,
}: {
  input: RefObject<HTMLInputElement | null>;
  noun: "馆藏" | "悬赏";
  placeholder: string;
  query: string;
  onChange: (value: string) => void;
  onEnter?: () => void;
}) {
  useEffect(() => {
    const focus = (event: KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        event.isComposing ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        (event.key !== "/" && event.key !== "／") ||
        document.querySelector("dialog[open]")
      )
        return;
      if (
        event.target instanceof Element &&
        event.target.closest("input,select,textarea,[contenteditable]")
      )
        return;
      event.preventDefault();
      input.current?.focus();
    };
    window.addEventListener("keydown", focus);
    return () => window.removeEventListener("keydown", focus);
  }, [input]);

  return (
    <div className="ml-auto flex w-full min-w-0 items-center gap-2 rounded-lg border border-border bg-background px-3 focus-within:ring-1 focus-within:ring-ring sm:w-80">
      <Search className="size-4 shrink-0 text-muted-foreground" />
      <input
        ref={input}
        type="search"
        placeholder={placeholder}
        aria-label={"查找" + noun}
        className="h-9 min-w-0 flex-1 bg-transparent text-[13px] outline-none placeholder:text-muted-foreground [&::-webkit-search-cancel-button]:hidden"
        value={query}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          // Prevent the same Enter from activating the first button in the new dialog.
          if (event.key === "Enter") {
            event.preventDefault();
            onEnter?.();
          }
          if (event.key === "Escape" && query) {
            event.preventDefault();
            onChange("");
          }
        }}
      />
      {query ? (
        <button
          type="button"
          className="p-1"
          aria-label={"清除" + noun + "搜索"}
          onClick={() => {
            onChange("");
            input.current?.focus();
          }}
        >
          <X className="size-3.5" />
        </button>
      ) : (
        <kbd className="hidden rounded border px-1.5 text-[11px] text-muted-foreground sm:inline">
          /
        </kbd>
      )}
    </div>
  );
}
