// Reuse the last six one-page files for backward scroll. Keep at most two
// MCP calls in flight and discard queued work when the reader moves away.
export function createPdfSlices(fetchPage: (page: number) => Promise<string>) {
  const cache = new Map<number, Uint8Array>();
  const pending = new Map<number, Promise<Uint8Array>>();
  const queue: Array<() => void> = [];

  function pump() {
    while (pending.size < 2 && queue.length) queue.shift()!();
  }

  function request(page: number, signal: AbortSignal, priority: boolean): Promise<Uint8Array> {
    const bytes = cache.get(page);
    if (bytes) {
      cache.delete(page);
      cache.set(page, bytes);
      return Promise.resolve(bytes);
    }
    const running = pending.get(page);
    if (running) return running;
    return new Promise((resolve, reject) => {
      const abort = () => {
        const index = queue.indexOf(start);
        if (index !== -1) queue.splice(index, 1);
        reject(signal.reason);
      };
      const start = () => {
        signal.removeEventListener("abort", abort);
        if (signal.aborted) return reject(signal.reason);
        const existing = pending.get(page) ?? cache.get(page);
        if (existing) return resolve(existing);
        const job = fetchPage(page)
          .then((data) => {
            const binary = atob(data);
            const bytes = new Uint8Array(binary.length);
            for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
            cache.set(page, bytes);
            if (cache.size > 6) cache.delete(cache.keys().next().value!);
            return bytes;
          })
          .finally(() => {
            pending.delete(page);
            pump();
          });
        pending.set(page, job);
        resolve(job);
      };
      signal.addEventListener("abort", abort, { once: true });
      if (priority) queue.unshift(start);
      else queue.push(start);
      pump();
    });
  }
  return { request, forget: (page: number) => cache.delete(page) };
}

export type PdfSlices = ReturnType<typeof createPdfSlices>;
