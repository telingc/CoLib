import { Button } from "./ui/button";

export type OnlineStats = {
  enabled: boolean;
  today: number;
  week: number;
  total: number;
  last_at?: number;
};
const duration = (seconds: number) => {
  if (seconds < 60) return seconds + " 秒";
  const hours = Math.floor(seconds / 3600);
  return (hours ? hours + " 小时 " : "") + Math.floor((seconds % 3600) / 60) + " 分";
};

export function OnlineTime({
  stats,
  busy,
  unavailable,
  clear,
  confirmClear,
  run,
}: {
  stats: OnlineStats;
  busy: boolean;
  unavailable: boolean;
  clear: boolean;
  confirmClear: (value: boolean) => void;
  run: (action: string, extra: Record<string, string>, success: string) => void;
}) {
  if (clear)
    return (
      <>
        <p className="text-sm leading-relaxed">
          将停止这个账号在所有设备上的统计，并清除已记录的在线时长。此操作无法撤销，笔记和投稿热力图会保留。
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button size="sm" variant="outline" onClick={() => confirmClear(false)} disabled={busy}>
            取消
          </Button>
          <Button
            size="sm"
            variant="destructive"
            disabled={busy}
            onClick={() => run("time_clear", {}, "已清除时长并停止统计。")}
          >
            确认清除
          </Button>
        </div>
      </>
    );
  return (
    <>
      {(stats.enabled || stats.total > 0) && (
        <dl className="divide-y rounded-xl border px-3 text-sm">
          {(
            [
              ["今天", stats.today],
              ["近 7 天", stats.week],
              ["累计", stats.total],
            ] as const
          ).map(([key, value]) => (
            <div className="flex justify-between gap-3 py-2.5" key={key}>
              <dt className="text-muted-foreground">{key}</dt>
              <dd className="font-medium tabular-nums">{duration(value)}</dd>
            </div>
          ))}
        </dl>
      )}
      <div className="space-y-2 text-[13px] leading-relaxed text-muted-foreground">
        <p>
          开启后，统计这个账号所有设备上看板可见、连接正常的时间。多个窗口同时打开只算一次。在线时长不等于学习时长。
        </p>
        <p>
          服务器按 UTC
          日保存首次和末次连接时间及合计秒数。只有你能在看板查看，不记录阅读内容。随时可以暂停或清除。
        </p>
        {stats.enabled && (
          <p>
            {unavailable
              ? "暂时无法记录，连接恢复后会继续。"
              : "时长约每 15 秒记录一次，重新打开此页可查看最新合计。"}
          </p>
        )}
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2">
        {stats.total > 0 && (
          <Button
            variant="ghost"
            size="sm"
            className="mr-auto text-muted-foreground"
            disabled={busy}
            onClick={() => confirmClear(true)}
          >
            清除记录
          </Button>
        )}
        {stats.enabled ? (
          <Button
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => run("time_pause", {}, "已暂停，之前的时长会保留。")}
          >
            暂停统计
          </Button>
        ) : (
          <Button
            size="sm"
            disabled={busy}
            onClick={() => run("time_enable", {}, "已开启时长统计。")}
          >
            {stats.total ? "继续统计" : "开启统计"}
          </Button>
        )}
      </div>
    </>
  );
}
