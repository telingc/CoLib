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
const H = 160;
const DENSITIES = [8, 11, 14, 17];

type ShapeSpec =
  | { kind: "circle"; cx: number; cy: number; r: number; tone: number }
  | {
      kind: "ring";
      cx: number;
      cy: number;
      r: number;
      sw: number;
      tone: number;
    }
  | {
      kind: "rect";
      x: number;
      y: number;
      w: number;
      h: number;
      rx: number;
      rot: number;
      tone: number;
    }
  | { kind: "tri"; points: string; tone: number }
  | { kind: "sector"; d: string; tone: number };

export function HalftoneGeoCover({
  seed,
  accentColor,
  isDark,
  className,
}: HalftoneGeoCoverProps) {
  const art = useMemo(() => {
    const h = hashSeed(seed || "colib");
    const rng = mulberry32(h);

    // Random Bauhaus / Kaggle geometric compositions (base layer + masked contrast layer)
    const makeShapes = (count: number): ShapeSpec[] => {
      const shapes: ShapeSpec[] = [];
      for (let i = 0; i < count; i++) {
        const pick = Math.floor(rng() * 5);
        const tone = i % 3;
        if (pick === 0) {
          // Corner or edge quarter/semi circle
          const corner = Math.floor(rng() * 4);
          const cx = corner % 2 === 0 ? rng() * 90 : W - rng() * 90;
          const cy = corner < 2 ? rng() * 50 : H - rng() * 50;
          const r = 36 + rng() * 68;
          shapes.push({ kind: "circle", cx, cy, r, tone });
        } else if (pick === 1) {
          // Bold triangle
          const bx = 40 + rng() * (W - 80);
          const by = 25 + rng() * (H - 50);
          const s = 38 + rng() * 58;
          const a0 = rng() * Math.PI * 2;
          const pts = [0, 1, 2]
            .map((k) => {
              const a = a0 + (k * Math.PI * 2) / 3;
              return `${(bx + Math.cos(a) * s).toFixed(1)},${(by + Math.sin(a) * s).toFixed(1)}`;
            })
            .join(" ");
          shapes.push({ kind: "tri", points: pts, tone });
        } else if (pick === 2) {
          // Tilted geometric pill / ribbon block
          const w = 48 + rng() * 110;
          const bh = 22 + rng() * 46;
          const x = rng() * (W - 40) - 20;
          const y = rng() * (H - 20) - 10;
          const rot = Math.round((rng() - 0.5) * 90);
          const rx = rng() > 0.45 ? Math.min(w, bh) * 0.5 : 4;
          shapes.push({ kind: "rect", x, y, w, h: bh, rx, rot, tone });
        } else if (pick === 3) {
          // Bold architectural concentric ring
          const cx = 36 + rng() * (W - 72);
          const cy = 24 + rng() * (H - 48);
          const r = 24 + rng() * 44;
          const sw = 8 + rng() * 14;
          shapes.push({ kind: "ring", cx, cy, r, sw, tone });
        } else {
          // Sweeping arch sector
          const x0 = Math.round(rng() * (W - 100));
          const y0 = Math.round(rng() * (H - 60));
          const rad = Math.round(52 + rng() * 64);
          const flip = rng() > 0.5 ? 1 : 0;
          const d = `M ${x0} ${y0} A ${rad} ${rad} 0 0 ${flip} ${x0 + rad} ${y0 + rad} L ${x0} ${y0 + rad} Z`;
          shapes.push({ kind: "sector", d, tone });
        }
      }
      return shapes;
    };

    const baseShapes = makeShapes(4 + (h % 2));
    const maskedShapes = makeShapes(3 + ((h >> 3) % 2));

    // Random-density halftone dot-matrix mask
    const step = DENSITIES[(h >> 5) % DENSITIES.length];
    const angle = rng() * Math.PI * 2;
    const vx = Math.cos(angle);
    const vy = Math.sin(angle);
    const radialMode = rng() > 0.45;
    const ox = 0.15 + rng() * 0.7;
    const oy = 0.15 + rng() * 0.7;

    const maskDots: Array<{ cx: number; cy: number; r: number }> = [];
    const bgDots: Array<{ cx: number; cy: number; r: number; op: number }> = [];

    const cols = Math.ceil(W / step) + 1;
    const rows = Math.ceil(H / step) + 1;

    for (let row = 0; row < rows; row++) {
      for (let col = 0; col < cols; col++) {
        const cx = (col + (row % 2 === 0 ? 0.35 : 0.75)) * step;
        const cy = (row + 0.5) * step;
        if (cx < -step || cx > W + step || cy < -step || cy > H + step) continue;

        const nx = cx / W;
        const ny = cy / H;
        let t: number;
        if (radialMode) {
          const dist = Math.hypot((nx - ox) * 1.15, ny - oy);
          t = Math.max(0, Math.min(1, 1.08 - dist * 1.05));
        } else {
          const proj = (nx - 0.5) * vx + (ny - 0.5) * vy + 0.5;
          t = Math.max(0, Math.min(1, proj * 1.05));
        }

        const mr = Math.max(0.45, step * (0.1 + t * 0.4));
        maskDots.push({ cx, cy, r: mr });
        if (t > 0.16) {
          bgDots.push({
            cx,
            cy,
            r: Math.max(0.5, mr * 0.42),
            op: 0.08 + t * (isDark ? 0.28 : 0.22),
          });
        }
      }
    }

    return { baseShapes, maskedShapes, maskDots, bgDots };
  }, [seed, isDark]);

  const hexId = useMemo(() => hashSeed(seed || "colib").toString(16), [seed]);
  const maskId = `ht-mask-${hexId}`;
  const gradId = `ht-bg-${hexId}`;

  const toneStyle = (tone: number, contrastLayer: boolean) => {
    if (contrastLayer) {
      return tone === 0
        ? { fill: accentColor, fillOpacity: isDark ? 0.9 : 0.85 }
        : tone === 1
          ? { fill: "var(--foreground)", fillOpacity: isDark ? 0.28 : 0.18 }
          : { fill: accentColor, fillOpacity: isDark ? 0.58 : 0.5 };
    }
    return tone === 0
      ? { fill: accentColor, fillOpacity: isDark ? 0.24 : 0.18 }
      : tone === 1
        ? { fill: accentColor, fillOpacity: isDark ? 0.42 : 0.34 }
        : { fill: "var(--foreground)", fillOpacity: isDark ? 0.09 : 0.07 };
  };

  const renderShape = (s: ShapeSpec, idx: number, contrastLayer: boolean) => {
    const st = toneStyle(s.tone, contrastLayer);
    if (s.kind === "circle") {
      return <circle key={idx} cx={s.cx} cy={s.cy} r={s.r} {...st} />;
    }
    if (s.kind === "ring") {
      return (
        <circle
          key={idx}
          cx={s.cx}
          cy={s.cy}
          r={s.r}
          fill="none"
          stroke={st.fill}
          strokeOpacity={st.fillOpacity}
          strokeWidth={s.sw}
        />
      );
    }
    if (s.kind === "tri") {
      return <polygon key={idx} points={s.points} {...st} />;
    }
    if (s.kind === "sector") {
      return <path key={idx} d={s.d} {...st} />;
    }
    return (
      <rect
        key={idx}
        x={s.x}
        y={s.y}
        width={s.w}
        height={s.h}
        rx={s.rx}
        transform={`rotate(${s.rot} ${s.x + s.w / 2} ${s.y + s.h / 2})`}
        {...st}
      />
    );
  };

  return (
    <svg
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="xMidYMid slice"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={gradId} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop
            offset="0%"
            stopColor={accentColor}
            stopOpacity={isDark ? 0.22 : 0.14}
          />
          <stop
            offset="100%"
            stopColor={accentColor}
            stopOpacity={isDark ? 0.04 : 0.03}
          />
        </linearGradient>

        <mask id={maskId}>
          <rect width={W} height={H} fill="black" />
          {art.maskDots.map((d, i) => (
            <circle
              key={i}
              cx={d.cx.toFixed(1)}
              cy={d.cy.toFixed(1)}
              r={d.r.toFixed(2)}
              fill="white"
            />
          ))}
        </mask>
      </defs>

      {/* Soft accent wash */}
      <rect width={W} height={H} fill={`url(#${gradId})`} />

      {/* Kaggle Bauhaus base geometry */}
      <g>{art.baseShapes.map((s, i) => renderShape(s, i, false))}</g>

      {/* Halftone-masked contrasting geometric shapes */}
      <g mask={`url(#${maskId})`}>
        {art.maskedShapes.map((s, i) => renderShape(s, i, true))}
      </g>

      {/* Crisp random-density gradient dot-matrix accent field */}
      <g>
        {art.bgDots.map((d, i) => (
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
    </svg>
  );
}
