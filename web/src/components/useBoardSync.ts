import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import type { DashboardData, MemberFocus, Revisions } from "@/lib/types";

export interface Notice {
  id: number;
  actor_id: string;
  kind: "claim" | "archive" | "wiki" | "edit" | "submit" | "request_changes" | "accept";
  target: string;
  title: string;
  created_at: string;
  seen: boolean;
}
type Inbox = { cursor: string; unread: number; items: Notice[]; next?: string };
interface Changes {
  notebook?: { rev: number; pending: number };
  time_enabled?: boolean;
  time_paused?: boolean;
  release?: { version: string; unseen: boolean; client?: string; updated: boolean };
  client_update?: { version: string; url: string };
  viewer_id: string;
  revision: Revisions;
  inbox: Inbox;
  focus?: MemberFocus;
  patch?: Partial<DashboardData>;
}
const empty: Inbox = { cursor: "", unread: 0, items: [] };

// One poll per visible tab for every view. The cursor belongs to the immutable
// content we actually displayed, never to a request that was sent or dropped.
export function useBoardSync(
  client: RefObject<App | null>,
  board: DashboardData | null,
  setBoard: Dispatch<SetStateAction<DashboardData | null>>,
  enabled: boolean,
  onFocus: (focus: MemberFocus | null) => void,
) {
  const current = useRef(board);
  const navigate = useRef(onFocus);
  const [notebook, setNotebook] = useState<Changes["notebook"]>();
  const [inbox, setInbox] = useState(empty);
  const [offline, setOffline] = useState(false);
  const [counterPaused, setCounterPaused] = useState(false);
  const setTracking = useRef<(value: boolean) => void>(() => {});
  const [busy, setBusy] = useState(false);
  const [update, setUpdate] = useState<Changes["client_update"]>();
  const [releaseInfo, setRelease] = useState<Changes["release"]>();
  const [dismissed, setDismissed] = useState("");
  const check = useRef<(manual: boolean) => void>(() => {});
  const inboxRef = useRef(empty);
  useLayoutEffect(() => {
    current.current = board;
    navigate.current = onFocus;
  });
  const saveInbox = useCallback((value: Inbox) => {
    inboxRef.current = value;
    setInbox(value);
  }, []);
  const viewer = board?.viewer_id;
  const seenRequest = useRef(0);
  useLayoutEffect(() => {
    seenRequest.current++;
    setNotebook(undefined);
    setUpdate(undefined);
    setRelease(undefined);
    setDismissed("");
    saveInbox(empty);
    setOffline(false);
    setBusy(false);
  }, [viewer, saveInbox]);

  useEffect(() => {
    if (!enabled) return;
    let disposed = false,
      pending = false,
      failures = 0;
    let queued: boolean | undefined;
    let timer: number | undefined;
    let tracking = false;
    let tab: string | undefined;
    let pulseAt = 0;
    // Piggyback on the regular poll every ~15 seconds. A new, unlinked
    // random ID starts on each visible interval, even after an offline gap.
    const sample = () => {
      if (!tracking || (tab && performance.now() < pulseAt)) return;
      if (!tab)
        tab = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
          b.toString(16).padStart(2, "0"),
        ).join("");
      pulseAt = performance.now() + 15000;
      return tab;
    };
    const leave = () => {
      const last = tab;
      tab = undefined;
      if (!tracking || !last) return;
      // Closing a host may drop the last event. Never extrapolate after it.
      void client.current
        ?.callServerTool(
          { name: "app_devices", arguments: { action: "time_stop", visible_tab: last } },
          { timeout: 3000 },
        )
        .catch(() => {});
    };
    const poll = async (manual = false) => {
      const app = client.current;
      if (!app || disposed || document.hidden) return;
      if (pending) {
        queued = manual || !!queued;
        return;
      }
      window.clearTimeout(timer);
      pending = true;
      if (manual) setBusy(true);
      const initial = current.current;
      const inboxAtStart = inboxRef.current;
      const visibleTab = sample();
      try {
        const result = await app.callServerTool(
          {
            name: "app_sync",
            arguments: {
              since: initial?.revision,
              inbox_cursor: inboxAtStart.cursor,
              force: manual,
              ...(visibleTab && { visible_tab: visibleTab }),
            },
          },
          { timeout: 12000 },
        );
        if (disposed || app !== client.current) return;
        const delta = result.structuredContent as unknown as Changes;
        if (
          result.isError ||
          !delta?.revision ||
          !delta.inbox ||
          (viewer && viewer !== delta.viewer_id)
        ) {
          throw new Error("无法确认同步状态");
        }
        failures = 0;
        if (delta.notebook)
          setNotebook((old) =>
            old?.rev === delta.notebook?.rev && old?.pending === delta.notebook?.pending
              ? old
              : delta.notebook,
          );
        tracking = Boolean(delta.time_enabled);
        if (!tracking) tab = undefined;
        if (visibleTab || !tracking) setCounterPaused(Boolean(delta.time_paused));
        const release = delta.client_update;
        const info = delta.release;
        setRelease((prev) =>
          prev?.version === info?.version &&
          prev?.client === info?.client &&
          prev?.unseen === info?.unseen &&
          prev?.updated === info?.updated
            ? prev
            : info,
        );
        if (!release || /^https:\/\/|^http:\/\/(127\.0\.0\.1|localhost)(:|\/)/.test(release.url))
          setUpdate((old) =>
            old?.version === release?.version && old?.url === release?.url ? old : release,
          );
        setOffline(false);
        if (current.current !== initial) return;
        const replaced = !!initial?.revision && initial.revision.epoch !== delta.revision.epoch;
        if (replaced) {
          seenRequest.current++;
          saveInbox(delta.inbox.items ? delta.inbox : empty);
        } else if (delta.inbox.items && inboxRef.current === inboxAtStart) saveInbox(delta.inbox);
        if (delta.patch) {
          const { mode: _mode, ...patch } = delta.patch;
          // Keep the shape of the current screen, including its deep link.
          // A response racing a local mutation must never undo that mutation.
          setBoard((old) =>
            old !== initial
              ? old
              : ({
                  ...(replaced ? {} : old),
                  ...patch,
                  mode: old?.mode ?? "overview",
                  revision: delta.revision,
                } as DashboardData),
          );
        }
        if (!document.hidden && !replaced) navigate.current(delta.focus ?? null);
      } catch {
        failures++;
        tab = undefined;
        if (!disposed && (manual || failures > 1)) setOffline(true);
      } finally {
        pending = false;
        if (!disposed) {
          if (manual) setBusy(false);
          if (queued !== undefined) {
            const force = queued;
            queued = undefined;
            timer = window.setTimeout(() => void poll(force), 0);
          } else if (!document.hidden) {
            timer = window.setTimeout(() => void poll(), Math.min(30000, 2200 * 2 ** failures));
          }
        }
      }
    };
    check.current = poll;
    setTracking.current = (value) => {
      tracking = value;
      tab = undefined;
      setCounterPaused(false);
      if (value) void poll();
    };
    const wake = () => {
      window.clearTimeout(timer);
      if (!document.hidden) void poll();
      else leave();
    };
    const abort = new AbortController();
    for (const event of ["focus", "pageshow", "online"]) {
      window.addEventListener(event, wake, { signal: abort.signal });
    }
    document.addEventListener("visibilitychange", wake, { signal: abort.signal });
    window.addEventListener("pagehide", leave, { signal: abort.signal });
    window.addEventListener(
      "offline",
      () => {
        tab = undefined;
      },
      { signal: abort.signal },
    );
    window.addEventListener("colib-written", wake, { signal: abort.signal });
    wake();
    return () => {
      disposed = true;
      abort.abort();
      window.clearTimeout(timer);
      check.current = () => {};
      setTracking.current = () => {};
    };
  }, [client, enabled, viewer, setBoard, saveInbox]);

  const loadEarlier = async () => {
    const app = client.current;
    const first = inboxRef.current;
    if (!app || !first.next) return;
    const result = await app.callServerTool({
      name: "notifications",
      arguments: { unread_only: false, after: first.next },
    });
    // Ignore a late response after an identity change, mark-read or refresh.
    if (
      app !== client.current ||
      first !== inboxRef.current ||
      viewer !== current.current?.viewer_id
    )
      return;
    const page = result.structuredContent as unknown as Inbox;
    if (result.isError || !Array.isArray(page?.items)) throw new Error();
    if (page.cursor !== first.cursor) {
      check.current(true);
      return;
    }
    saveInbox({ ...page, items: [...first.items, ...page.items] });
  };

  const mark = async (id: number, through = false) => {
    const app = client.current;
    if (!app) return;
    const sequence = ++seenRequest.current;
    try {
      const result = await app.callServerTool({ name: "app_seen", arguments: { id, through } });
      const value = result.structuredContent as unknown as Inbox;
      if (
        app !== client.current ||
        viewer !== current.current?.viewer_id ||
        sequence !== seenRequest.current
      )
        return;
      if (result.isError || !value?.items) throw new Error();
      saveInbox(value);
    } catch {
      if (sequence === seenRequest.current) setOffline(true);
    }
  };
  return {
    inbox,
    notebook,
    release: releaseInfo,
    counterPaused,
    trackTime: (value: boolean) => setTracking.current(value),
    busy,
    offline,
    refresh: () => check.current(true),
    loadEarlier,
    mark,
    update: update && update.version !== dismissed ? update : undefined,
    dismissUpdate: () => setDismissed(update?.version ?? ""),
  };
}

export type BoardSync = ReturnType<typeof useBoardSync>;
