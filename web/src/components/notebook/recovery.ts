import type { RawInput } from "./types";

// Editor text is private to this device. Never persist an access token,
// review guard, filename, upload grant or a decision to publish.
export type Recovery = { id: string; raw: RawInput; updated: number };
const prefix = "colib:editor:v1:";
const maxAge = 7 * 86400000;

export function readInput(scope?: string): Recovery | undefined {
  if (!scope) return;
  try {
    const key = prefix + scope;
    const data = JSON.parse(localStorage.getItem(key) ?? "null");
    if (!data) return;
    if (
      !Number.isFinite(data.updated) ||
      Date.now() - data.updated > maxAge ||
      typeof data.id !== "string" ||
      !/^manual-[a-f0-9]{32}$/.test(data.id) ||
      typeof data.raw?.content !== "string" ||
      typeof data.raw.title !== "string"
    ) {
      localStorage.removeItem(key);
      return;
    }
    const { title, content, note_date } = data.raw;
    return {
      id: data.id,
      updated: data.updated,
      raw: { title, content, note_date: typeof note_date === "string" ? note_date : undefined },
    };
  } catch {
    return;
  }
}

export function keepInput(scope: string | undefined, data: Recovery) {
  if (!scope) return false;
  try {
    localStorage.setItem(prefix + scope, JSON.stringify(data));
    return true;
  } catch {
    return false;
  }
}

export function clearInput(scope?: string, id?: string) {
  if (!scope || !id) return;
  try {
    if (readInput(scope)?.id === id) localStorage.removeItem(prefix + scope);
  } catch {
    /* Storage can be revoked by the host during a request. */
  }
}
