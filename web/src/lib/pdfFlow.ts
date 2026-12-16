// All positions are CSS pixels. Unknown pages start with a paper aspect ratio.
// Index only measured deviations, so a jump to p.1000 needs no intermediate slices.
const gap = 12;
export const inset = 9;

export function pdfFlow(
  total: number,
  frame: { width: number; height: number },
  zoom: number,
  ratios: ReadonlyMap<number, number>,
) {
  const width = Math.max(1, Math.floor((frame.width - 2 * inset) * zoom));
  // A very wide slide still gets a small band of breathing room. This also
  // bounds the number of canvases in a single window on a tall sidebar.
  const minHeight = Math.max(48, Math.ceil(frame.height / 6));
  const height = (ratio: number) => Math.max(minHeight, Math.round(width * ratio));
  const base = height(Math.SQRT2);
  const measured = Array.from(ratios).sort(([a], [b]) => a - b);
  const extra = [0];
  for (const [, ratio] of measured) extra.push(extra[extra.length - 1] + height(ratio) - base);

  function top(page: number) {
    let lo = 0,
      hi = measured.length;
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      if (measured[mid][0] < page) lo = mid + 1;
      else hi = mid;
    }
    return (page - 1) * (base + gap) + extra[lo];
  }
  function pageAt(offset: number) {
    let lo = 1,
      hi = total;
    while (lo < hi) {
      const mid = Math.ceil((lo + hi) / 2);
      if (top(mid) <= offset) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  }
  const pageHeight = (n: number) => height(ratios.get(n) ?? Math.SQRT2);
  const contentHeight = top(total) + Math.max(frame.height, pageHeight(total) + 2 * inset);
  const contentWidth = Math.max(frame.width, width + 2 * inset);

  // Follow the upper third of the viewport. A small strip of the next page
  // at the bottom never takes over the bookmark.
  function windowAt(offset: number) {
    const first = pageAt(offset);
    const band = Math.min(Math.floor(frame.height * 0.32), pageHeight(first) * 0.45);
    const current = pageAt(offset + band);
    const ahead = Math.min(180, frame.height * 0.22);
    const start = pageAt(offset - ahead);
    const end = pageAt(offset + frame.height + ahead);
    return { current, start, end };
  }
  return { width, top, pageAt, pageHeight, contentWidth, contentHeight, windowAt };
}
