import { useMemo } from "react";

interface HalftoneGeoCoverProps {
  seed: string;
  accentColor: string;
  isDark: boolean;
  className?: string;
}

function hashSeed(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function mulberry32(seed: number) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const W = 320;
const H = 152;

export function HalftoneGeoCover({
  seed,
  accentColor,
  isDark,
  className,
}: HalftoneGeoCoverProps) {
  const art = useMemo(() => {
    const h = hashSeed(seed || "colib");
    const rng = mulberry32(h);
    const variant = h % 4;

    // Gradient halftone vector
    const angle = rng() * Math.PI * 2;
    const vx = Math.cos(angle);
    const vy = Math.sin(angle);
    const focusX = 0.25 + rng() * 0.5;
    const focusY = 0.2 + rng() * 0.6;

    const cols = 18;
    const rows = 9;
    const dots: Array<{ cx: number; cy: number; r: number; op: number }> = [];
    for (let row = 0; row < rows; row++) {
      for (let col = 0; col < cols; col++) {
        const nx = (col + 0.5) / cols;
        const ny = (row + 0.5) / rows;
        const cx = nx * W;
        const cy = ny * H;
        const proj = ((nx - focusX) * vx + (ny - focusY) * vy) * 0.8 + 0.5;
        const dist = Math.hypot(nx - focusX, ny - focusY);
        const factor = Math.max(0.08, Math.min(1, 1.05 - dist * 0.72 + (proj - 0.5) * 0.35));
        const r = 0.45 + factor * 1.95;
        const op = 0.1 + factor * (isDark ? 0.34 : 0.28);
        dots.push({ cx, cy, r, op });
      }
    }

    const cx = W * (0.58 + (rng() - 0.5) * 0.18);
    const cy = H * (0.48 + (rng() - 0.5) * 0.16);
    const radii = [24, 42, 62, 84];
    const isoScale = 24 + Math.floor(rng() * 10);
    const stripes = Array.from({ length: 6 }, (_, i) => ({
      offset: i * 24 - 40,
      width: 1.1 + (i % 2) * 0.9,
      op: 0.18 + (i / 6) * 0.35,
    }));

    return {
      variant,
      dots,
      cx,
      cy,
      radii,
      isoScale,
      stripes,
      px: W * (0.28 + rng() * 0.16),
      py: H * (0.35 + rng() * 0.3),
    };
  }, [seed, isDark]);

  const gradId = useMemo(
    () => `ht-grad-${hashSeed(seed).toString(16)}`,
    [seed],
  );

  return (
    <svg
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="xMidYMid slice"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <radialGradient id={gradId} cx="72%" cy="32%" r="75%">
          <stop offset="0%" stopColor={accentColor} stopOpacity={isDark ? 0.2 : 0.14} />
          <stop offset="100%" stopColor={accentColor} stopOpacity={0.02} />
        </radialGradient>
      </defs>

      <rect width={W} height={H} fill={`url(#${gradId})`} />

      {/* Gradient halftone dot matrix */}
      <g>
        {art.dots.map((d, i) => (
          <circle
            key={i}
            cx={d.cx.toFixed(1)}
            cy={d.cy.toFixed(1)}
            r={d.r.toFixed(2)}
            fill={accentColor}
            fillOpacity={d.op.toFixed(2)}
          />
        ))}
      </g>

      {/* Variant geometric accents */}
      {art.variant === 0 && (
        <g fill="none" stroke={accentColor}>
          {art.radii.map((r, i) => (
            <circle
              key={r}
              cx={art.cx}
              cy={art.cy}
              r={r}
              strokeWidth={i === 1 ? 1.5 : 0.9}
              strokeOpacity={0.5 - i * 0.08}
              strokeDasharray={i % 2 === 1 ? "4 3" : undefined}
            />
          ))}
          <line
            x1={art.cx - 88}
            y1={art.cy}
            x2={art.cx + 88}
            y2={art.cy}
            strokeWidth={0.8}
            strokeOpacity={0.3}
          />
          <circle cx={art.cx} cy={art.cy} r={4.5} fill={accentColor} fillOpacity={0.85} />
        </g>
      )}

      {art.variant === 1 && (
        <g fill="none" stroke={accentColor} strokeLinecap="round" strokeLinejoin="round">
          {[1, 0.58].map((scale, idx) => {
            const s = art.isoScale * scale;
            const dx = s * 0.866;
            const dy = s * 0.5;
            const x = art.cx;
            const y = art.cy;
            return (
              <g key={idx} strokeWidth={idx === 0 ? 1.3 : 1} strokeOpacity={idx === 0 ? 0.55 : 0.35}>
                <polygon
                  points={`${x},${y - s} ${x + dx},${y - dy} ${x + dx},${y + dy} ${x},${y + s} ${x - dx},${y + dy} ${x - dx},${y - dy}`}
                />
                <polyline points={`${x - dx},${y - dy} ${x},${y} ${x + dx},${y - dy}`} />
                <line x1={x} y1={y} x2={x} y2={y + s} />
              </g>
            );
          })}
          <circle cx={art.cx} cy={art.cy} r={3.5} fill={accentColor} fillOpacity={0.9} />
        </g>
      )}

      {art.variant === 2 && (
        <g fill="none" stroke={accentColor}>
          {art.stripes.map((st, i) => (
            <line
              key={i}
              x1={art.cx + st.offset - 50}
              y1={H + 10}
              x2={art.cx + st.offset + 70}
              y2={-10}
              strokeWidth={st.width}
              strokeOpacity={st.op}
            />
          ))}
          <rect
            x={art.cx - 26}
            y={art.cy - 26}
            width={52}
            height={52}
            rx={10}
            strokeWidth={1.3}
            strokeOpacity={0.55}
            transform={`rotate(22 ${art.cx} ${art.cy})`}
          />
          <circle cx={art.px} cy={art.py} r={4} fill={accentColor} fillOpacity={0.8} />
        </g>
      )}

      {art.variant === 3 && (
        <g fill="none" stroke={accentColor}>
          <path
            d={`M 18 ${art.cy + 22} Q ${W * 0.36} ${art.cy - 38}, ${art.cx} ${art.cy} T ${W - 14} ${art.cy - 24}`}
            strokeWidth={1.5}
            strokeOpacity={0.55}
          />
          <path
            d={`M 18 ${art.cy + 34} Q ${W * 0.36} ${art.cy - 22}, ${art.cx} ${art.cy + 14} T ${W - 14} ${art.cy - 10}`}
            strokeWidth={0.9}
            strokeOpacity={0.32}
            strokeDasharray="3 3"
          />
          <line x1={art.cx} y1={14} x2={art.cx} y2={H - 14} strokeWidth={0.8} strokeOpacity={0.28} />
          <line x1={art.cx - 36} y1={art.cy} x2={art.cx + 36} y2={art.cy} strokeWidth={0.8} strokeOpacity={0.28} />
          <circle cx={art.cx} cy={art.cy} r={4.5} fill={accentColor} fillOpacity={0.88} />
        </g>
      )}
    </svg>
  );
}
