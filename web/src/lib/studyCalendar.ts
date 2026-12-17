import type { HeatmapDay } from "./types";

const DAY = 86400000;
const utc = (date: string) => Date.parse(date + "T00:00:00Z");
const iso = (time: number) => new Date(time).toISOString().slice(0, 10);

// Anchor pages to Monday, even when the viewport changes width. Old dates
// arrive sparsely. Never allocate a row of empty days for each year elapsed.
export function studyCalendar(days: HeatmapDay[], weeks: number, selected: string) {
  const today = days.at(-1)?.date;
  if (!today) return { visible: [] as HeatmapDay[], older: "", newer: "", past: false };
  const end = utc(today);
  const sunday = end + ((7 - new Date(end).getUTCDay()) % 7) * DAY;
  const span = 7 * weeks * DAY;
  const page = (time: number) => Math.floor((sunday - time) / span);
  const index = selected && selected >= days[0].date && selected <= today ? page(utc(selected)) : 0;
  const last = sunday - index * span;
  const start = Math.max(utc(days[0].date), last - span + DAY);
  const stop = Math.min(last, end);
  const from = iso(start),
    to = iso(stop);
  const existing = new Map<string, HeatmapDay>();
  let older = "",
    newer = "";
  for (const day of days) {
    if (day.date < from) {
      if (day.entries.length) older = day.date;
    } else if (day.date <= to) {
      existing.set(day.date, day);
    } else if (day.entries.length) {
      newer = day.date;
      break;
    }
  }
  const visible: HeatmapDay[] = [];
  for (let time = start; time <= stop; time += DAY) {
    const date = iso(time);
    visible.push(existing.get(date) ?? { date, entries: [] });
  }
  return { visible, older, newer: index ? newer || today : "", past: index > 0 };
}
