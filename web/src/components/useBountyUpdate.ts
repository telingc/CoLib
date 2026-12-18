import { useCallback, useRef, type RefObject } from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import type { BountyEntry, DashboardData } from "@/lib/types";
import type { UpdateBounty } from "@/lib/bounties";

export function useBountyUpdate(
  appRef: RefObject<App | null>,
  setDashboard: React.Dispatch<React.SetStateAction<DashboardData | null>>,
  navigation: RefObject<number>,
) {
  const revision = useRef(0);
  return useCallback<UpdateBounty>(
    async (entry, action, params) => {
      const app = appRef.current;
      if (!app) throw new Error("无法连接到共学服务器");
      // Lazy reads must never supersede an in-flight mutation.
      const rev = action === "detail" ? revision.current : ++revision.current;
      const visit = navigation.current;
      const current = () =>
        rev === revision.current && app === appRef.current && visit === navigation.current;
      const res = await app.callServerTool({
        name: "app_bounty",
        arguments: {
          action,
          bounty_id: entry.id,
          ...params,
          ...((action === "edit" || action === "submit") && { body_sha: entry.body_sha ?? "" }),
          ...(action === "archive" && { answers_sha: entry.answers?.sha }),
        },
      });
      if (res.isError) {
        const first = res.content?.[0];
        throw new Error(first && "text" in first ? String(first.text) : "悬赏更新失败，请重试");
      }
      const result = res.structuredContent as
        | {
            dashboard?: DashboardData;
            bounty?: BountyEntry;
            celebrate?: boolean;
            latest_receipt?: DashboardData["latest_receipt"];
          }
        | undefined;
      const dashboard = result?.dashboard;
      const fresh = dashboard?.bounties.find((b) => b.id === entry.id) || result?.bounty;
      if (!fresh || fresh.id !== entry.id) throw new Error("未收到悬赏回执，请刷新确认");
      if (action === "detail") return result?.celebrate ? { ...fresh, celebrate: true } : fresh;
      if (action !== "status")
        requestAnimationFrame(() => window.dispatchEvent(new Event("colib-written")));
      if (!current()) return entry;
      if (dashboard) {
        setDashboard((old) => ({ ...dashboard, revision: dashboard.revision ?? old?.revision }));
      } else if (
        fresh.answers?.sha !== entry.answers?.sha ||
        fresh.body_sha !== entry.body_sha ||
        fresh.body_revision !== entry.body_revision ||
        fresh.status !== entry.status ||
        fresh.claimants?.join(",") !== entry.claimants?.join(",") ||
        fresh.assessment?.id !== entry.assessment?.id ||
        fresh.assessment?.stale !== entry.assessment?.stale ||
        fresh.solved_at !== entry.solved_at
      ) {
        setDashboard(
          (previous) =>
            previous && {
              ...previous,
              latest_receipt: result?.latest_receipt ?? previous.latest_receipt,
              bounties: previous.bounties.map((b) => (b.id === entry.id ? fresh : b)),
            },
        );
        // A companion may have submitted a new Wiki at the same time as the answer.
        // Fetch the graph once on completion, never on an unchanged status tick.
        if (fresh.status === "solved" && action !== "archive") {
          void app
            .callServerTool({
              name: "dashboard",
              arguments: { view: "overview", update_focus: false },
            })
            .then((response) => {
              const up = response.structuredContent as unknown as DashboardData;
              if (
                current() &&
                !response.isError &&
                up?.bounties?.some(
                  (b) =>
                    b.id === fresh.id && b.status === "solved" && b.solved_at === fresh.solved_at,
                )
              )
                setDashboard(up);
            })
            .catch(() => {
              /* The detail already has the authoritative answer and link. */
            });
        }
      }
      return fresh;
    },
    [appRef, setDashboard, navigation],
  );
}
