import { memo, useId, useMemo } from "react";
import { seededRandom, visualSeed } from "@/lib/visualSeed";

interface CoverProps {
  seed: string;
  accentColor: string;
  isDark: boolean;
  className?: string;
}

// A small repeating print plate. Adjacent tickets cycle through different motifs.
export const coverPlates = [
  // Interlocking quarter-circle arches
  [
    "M0 0H48A48 48 0 0 1 0 48ZM48 48A48 48 0 0 1 96 0V48ZM48 48H96A48 48 0 0 1 48 96ZM0 96A48 48 0 0 1 48 48V96Z",
    "M0 0H26A26 26 0 0 1 0 26ZM70 48A26 26 0 0 1 96 22V48ZM48 48H74A26 26 0 0 1 48 74ZM22 96A26 26 0 0 1 48 70V96Z",
  ],
  // Offset triangular folds
  ["M0 0H48L0 48ZM48 48L96 0V48ZM0 48H48L0 96ZM48 96L96 48V96Z", "M48 0H96L48 48ZM0 96L48 48V96Z"],
  // Petals meeting at the centre
  [
    "M0 0Q48 0 48 48Q0 48 0 0M96 96Q48 96 48 48Q96 48 96 96",
    "M96 0Q48 0 48 48Q96 48 96 0M0 96Q48 96 48 48Q0 48 0 96",
  ],
  // Woven chevrons
  [
    "M0 0 48 28 96 0V24L48 52 0 24ZM0 48 48 76 96 48V72L48 100 0 72Z",
    "M0 24 48 52V76L0 48ZM48 28V4L96 -24V0ZM48 100V76L96 48V72Z",
  ],
  // Alternating half disks
  [
    "M0 24A24 24 0 0 1 48 24ZM48 24A24 24 0 0 0 96 24ZM0 72A24 24 0 0 0 48 72ZM48 72A24 24 0 0 1 96 72Z",
    "M0 24A24 24 0 0 0 48 24ZM48 72A24 24 0 0 0 96 72Z",
  ],
  // Scales
  [
    "M0 0H96A48 48 0 0 1 0 0M0 48A48 48 0 0 1 48 96H0ZM48 96A48 48 0 0 1 96 48V96Z",
    "M20 0H76A28 28 0 0 1 20 0M0 68A28 28 0 0 1 28 96H0ZM68 96A28 28 0 0 1 96 68V96Z",
  ],
];

// Four compound paths replace hundreds of individual dot elements. The wave,
// omissions and jitter break up the grid without blurring small thumbnails.
export function halftoneScreen(seed: number, width = 320, height = 160) {
  const random = seededRandom(seed);
  const phase = random() * Math.PI * 2;
  const spacing = 7 + random() * 1.9;
  const paths = ["", "", "", ""];
  const reverse = random() < 0.5;
  for (let y = 0; y <= height + 4; y += spacing) {
    for (let x = 0; x <= width + 4; x += spacing) {
      const wave = Math.sin(y / 32 + phase) * 0.11 + Math.sin(x / 44 - y / 64) * 0.075;
      const u = (reverse ? width - x : x) / width;
      const distance = Math.min(u + wave, 1.13 - u - wave + (height - y) / 380);
      const value = 1 - distance * 1.95 + random() * 0.28;
      if (value < 0.17 || random() < 0.07) continue;
      const jitter = () => (random() - 0.5) * 1.6;
      const index = Math.min(3, Math.floor(value * 3.5));
      paths[index] += "M" + (x + jitter()).toFixed(1) + " " + (y + jitter()).toFixed(1) + "h.01";
    }
  }
  return paths;
}

export const HalftoneGeoCover = memo(function HalftoneGeoCover({
  seed,
  accentColor,
  isDark,
  className,
}: CoverProps) {
  const hash = visualSeed(seed);
  const pattern = useId().replace(/[^a-z0-9_-]/gi, "");
  const index = Number(seed.match(/^Q-(\d+)/)?.[1]) || hash;
  const motif = coverPlates[(index - 1) % coverPlates.length];
  const dots = useMemo(() => halftoneScreen(hash), [hash]);
  const mix = (percentage: number, base: string) =>
    "color-mix(in oklab, " + accentColor + " " + percentage + "%, " + base + ")";
  const ground = isDark ? mix(36, "#171c29") : mix(27, "#fffdf9");
  const ink = isDark ? mix(74, "#1c2230") : mix(82, "#fff");
  const light = isDark ? mix(90, "#fff") : mix(10, "#fffefa");
  const shadow = mix(62, "#10182e");
  const unit = seed === "more" ? 62 : 88 + (hash % 23);
  return (
    <svg
      viewBox="0 0 320 160"
      preserveAspectRatio="xMidYMid slice"
      className={className}
      aria-hidden="true"
      focusable="false"
    >
      <defs>
        <pattern
          id={pattern}
          patternUnits="userSpaceOnUse"
          width={unit}
          height={unit}
          x={-(hash % 40)}
          y={-((hash >>> 7) % 32)}
          viewBox="0 0 96 96"
        >
          <rect width="96" height="96" fill={ground} />
          <path d={motif[0]} fill={ink} />
          <path d={motif[1]} fill={light} fillOpacity={isDark ? 0.64 : 0.82} />
        </pattern>
      </defs>
      <rect width="320" height="160" fill={ground} />
      <rect width="320" height="160" fill={"url(#" + pattern + ")"} />
      <g stroke={isDark ? "#faf6ff" : shadow} opacity={isDark ? 0.66 : 0.79} strokeLinecap="round">
        {dots.map((d, i) => (
          <path key={i} d={d} strokeWidth={[1.6, 2.8, 4.4, 6.1][i]} />
        ))}
      </g>
    </svg>
  );
});
