import { coverPlates, halftoneScreen } from "@/components/HalftoneGeoCover";
import { memberPalette } from "@/lib/memberColors";
import { visualSeed } from "@/lib/visualSeed";

export function JoinCover() {
  const dots = halftoneScreen(visualSeed("colib-join"), 384, 96);
  return (
    <svg viewBox="0 0 384 96" className="join-cover" aria-hidden="true" focusable="false">
      {[2, 0, 4, 2].map((plate, i) => (
        <g key={i} transform={`translate(${i * 96})`} color={memberPalette[i][0]}>
          <rect width="96" height="96" className="join-tint" />
          <path d={coverPlates[plate][0]} className="join-ink" />
          <path d={coverPlates[plate][1]} fill="var(--paper)" />
        </g>
      ))}
      <g className="join-dots" strokeLinecap="round">
        {dots.map((d, i) => (
          <path key={i} d={d} strokeWidth={[1, 1.6, 2.3, 3.2][i]} />
        ))}
      </g>
    </svg>
  );
}
