import { useSyncExternalStore } from "react";

interface Place {
  id: string;
  page: number;
  pages: number;
  updated?: string;
}

type Places = ReadonlyMap<string, Place>;
const sessions = new Map<string, Places>();
const listeners = new Set<() => void>();
const storageKey = (viewer?: string) => JSON.stringify(["colib.reading.v1", viewer || null]);

// Read a single bounded record on first use. The opaque origin of a sandboxed
// MCP pane may forbid storage. In that case keep positions for this pane only.
function places(viewer?: string): Places {
  const key = storageKey(viewer);
  const existing = sessions.get(key);
  if (existing) return existing;
  const initial = new Map<string, Place>();
  if (viewer) {
    try {
      const data: unknown = JSON.parse(localStorage.getItem(key) || "[]");
      if (Array.isArray(data)) {
        for (const item of data.slice(0, 128)) {
          if (
            typeof item?.id === "string" &&
            Number.isInteger(item.page) &&
            Number.isInteger(item.pages) &&
            item.page > 0 &&
            item.page <= item.pages
          )
            initial.set(item.id, item);
        }
      }
    } catch {
      /* local storage unavailable */
    }
  }
  sessions.set(key, initial);
  return initial;
}

function subscribe(cb: () => void) {
  listeners.add(cb);
  return () => {
    listeners.delete(cb);
  };
}

export function useBookmarks(viewer?: string) {
  return useSyncExternalStore(subscribe, () => places(viewer));
}

export function markPage(
  viewer: string | undefined,
  id: string,
  pages: number,
  page: number,
  updated?: string,
) {
  const previous = places(viewer);
  const last = previous.get(id);
  if (
    page < 1 ||
    page > pages ||
    (last?.page === page &&
      last.pages === pages &&
      last.updated === updated &&
      previous.keys().next().value === id)
  )
    return;
  const next = new Map<string, Place>([[id, { id, page, pages, updated }]]);
  for (const [name, place] of previous) {
    if (name !== id) next.set(name, place);
    if (next.size === 128) break;
  }
  const key = storageKey(viewer);
  sessions.set(key, next);
  if (viewer) {
    try {
      localStorage.setItem(key, JSON.stringify([...next.values()]));
    } catch {
      /* session fallback */
    }
  }
  for (const cb of listeners) cb();
}
