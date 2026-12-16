import type { DashboardMember } from "./types";

// Only adapt the original light/dark pairs. One customized value opts out
// for both themes. The server and the user's saved palette stay untouched.
const palette = new Map<string, [string, string]>([
  ["#16a34a/#4ade80", ["#237f66", "#62be9f"]],
  ["#2563eb/#60a5fa", ["#486eb4", "#88abe8"]],
  ["#ea580c/#fb923c", ["#b15b28", "#e89c65"]],
  ["#7c3aed/#a78bfa", ["#8860ad", "#bd99e5"]],
]);

export const memberPalette = Array.from(palette.values());
export const celebrationColors = memberPalette.map(([, lighter]) => lighter);

export function memberInk(member: DashboardMember | undefined, dark: boolean): string {
  if (member) {
    const pair = palette.get((member.light_color + "/" + member.dark_color).toLowerCase());
    const color = pair ? pair[dark ? 1 : 0] : dark ? member.dark_color : member.light_color;
    if (color) return color;
  }
  return dark ? "#91b4c6" : "#416476";
}
