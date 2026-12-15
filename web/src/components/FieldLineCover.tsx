import { useMemo } from "react";

interface FieldLineCoverProps {
  seed: string;
  accentColor: string;
  isDark: boolean;
  className?: string;
}

interface Charge {
  x: number;
  y: number;
  q: number;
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
const EPS2 = 160;

function computePotential(charges: Charge[], x: number, y: number): number {
  let v = 0;
  for (const c of charges) {
    const dx = x - c.x;
    const dy = y - c.y;
    v += c.q / Math.sqrt(dx * dx + dy * dy + EPS2);
  }
  return v;
}

function computeField(charges: Charge[], x: number, y: number): [number, number] {
  let ex = 0;
  let ey = 0;
  for (const c of charges) {
    const dx = x - c.x;
    const dy = y - c.y;
    const r2 = dx * dx + dy * dy + EPS2;
    const inv = c.q / (r2 * Math.sqrt(r2));
    ex += dx * inv;
    ey += dy * inv;
  }
  return [ex, ey];
}

function traceStreamline(
  charges: Charge[],
  sx: number,
  sy: number,
  dir: 1 | -1,
): string | null {
  const pts: string[] = [];
  let x = sx;
  let y = sy;
  const step = 4.2;
  const maxSteps = 54;

  for (let i = 0; i < maxSteps; i++) {
    if (x < -12 || x > W + 12 || y < -12 || y > H + 12) break;
    pts.push(`${x.toFixed(1)},${y.toFixed(1)}`);

    const [ex1, ey1] = computeField(charges, x, y);
    const m1 = Math.hypot(ex1, ey1);
    if (m1 < 1e-7) break;
    const ux1 = (ex1 / m1) * dir;
    const uy1 = (ey1 / m1) * dir;

    const mx = x + ux1 * step * 0.5;
    const my = y + uy1 * step * 0.5;
    const [ex2, ey2] = computeField(charges, mx, my);
    const m2 = Math.hypot(ex2, ey2);
    if (m2 < 1e-7) break;
    const nx = x + (ex2 / m2) * dir * step;
    const ny = y + (ey2 / m2) * dir * step;

    let hitCharge = false;
    for (const c of charges) {
      if (Math.hypot(nx - c.x, ny - c.y) < 7.5 && i > 2) {
        pts.push(`${c.x.toFixed(1)},${c.y.toFixed(1)}`);
        hitCharge = true;
        break;
      }
    }
    x = nx;
    y = ny;
    if (hitCharge) break;
  }

  if (pts.length < 3) return null;
  return `M${pts[0]} L${pts.slice(1).join(" L")}`;
}

function buildEquipotentialPath(charges: Charge[]): string {
  const cols = 32;
  const rows = 16;
  const dx = W / cols;
  const dy = H / rows;
  const grid: number[][] = [];
  let maxAbs = 0;

  for (let r = 0; r <= rows; r++) {
    const row: number[] = [];
    for (let c = 0; c <= cols; c++) {
      const v = computePotential(charges, c * dx, r * dy);
      row.push(v);
      const av = Math.abs(v);
      if (av > maxAbs) maxAbs = av;
    }
    grid.push(row);
  }

  if (maxAbs < 1e-6) return "";
  const levels = [-0.55, -0.28, -0.1, 0.1, 0.28, 0.55].map((k) => k * maxAbs);
  const segs: string[] = [];

  const interp = (a: number, b: number, level: number) => {
    const denom = b - a;
    if (Math.abs(denom) < 1e-9) return 0.5;
    return (level - a) / denom;
  };

  for (const lvl of levels) {
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        const v0 = grid[r][c];
        const v1 = grid[r][c + 1];
        const v2 = grid[r + 1][c + 1];
        const v3 = grid[r + 1][c];

        const crossings: [number, number][] = [];
        if ((v0 < lvl) !== (v1 < lvl)) {
          crossings.push([(c + interp(v0, v1, lvl)) * dx, r * dy]);
        }
        if ((v1 < lvl) !== (v2 < lvl)) {
          crossings.push([(c + 1) * dx, (r + interp(v1, v2, lvl)) * dy]);
        }
        if ((v3 < lvl) !== (v2 < lvl)) {
          crossings.push([(c + interp(v3, v2, lvl)) * dx, (r + 1) * dy]);
        }
        if ((v0 < lvl) !== (v3 < lvl)) {
          crossings.push([c * dx, (r + interp(v0, v3, lvl)) * dy]);
        }

        if (crossings.length >= 2) {
          segs.push(
            `M${crossings[0][0].toFixed(1)},${crossings[0][1].toFixed(1)} L${crossings[1][0].toFixed(1)},${crossings[1][1].toFixed(1)}`,
          );
          if (crossings.length === 4) {
            segs.push(
              `M${crossings[2][0].toFixed(1)},${crossings[2][1].toFixed(1)} L${crossings[3][0].toFixed(1)},${crossings[3][1].toFixed(1)}`,
            );
          }
        }
      }
    }
  }

  return segs.join(" ");
}

export function FieldLineCover({
  seed,
  accentColor,
  isDark,
  className,
}: FieldLineCoverProps) {
  const { charges, streamlines, equipotentials, gradAngle } = useMemo(() => {
    const rng = mulberry32(hashSeed(seed));
    const count = rng() > 0.55 ? 3 : 2;
    const generated: Charge[] = [];

    for (let i = 0; i < count; i++) {
      const bandW = (W - 96) / count;
      const x = 48 + bandW * i + (0.25 + rng() * 0.5) * bandW;
      const y = 34 + rng() * (H - 68);
      const q = i % 2 === 0 ? 1 : -(0.75 + rng() * 0.5);
      generated.push({ x, y, q });
    }

    const lines: string[] = [];
    for (const ch of generated) {
      const nSeeds = 7;
      const dir: 1 | -1 = ch.q > 0 ? 1 : -1;
      const baseAngle = rng() * Math.PI * 2;
      for (let k = 0; k < nSeeds; k++) {
        const a = baseAngle + (k / nSeeds) * Math.PI * 2;
        const sx = ch.x + Math.cos(a) * 9;
        const sy = ch.y + Math.sin(a) * 9;
        const d = traceStreamline(generated, sx, sy, dir);
        if (d) lines.push(d);
      }
    }

    const eq = buildEquipotentialPath(generated);
    const angle = Math.round(rng() * 140 + 20);
    return {
      charges: generated,
      streamlines: lines,
      equipotentials: eq,
      gradAngle: angle,
    };
  }, [seed]);

  const gradId = useMemo(
    () => `fl-bg-${hashSeed(seed).toString(36)}`,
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
        <linearGradient
          id={gradId}
          gradientTransform={`rotate(${gradAngle})`}
        >
          <stop
            offset="0%"
            stopColor={accentColor}
            stopOpacity={isDark ? 0.18 : 0.12}
          />
          <stop
            offset="100%"
            stopColor={accentColor}
            stopOpacity={isDark ? 0.04 : 0.03}
          />
        </linearGradient>
      </defs>

      <rect width={W} height={H} fill={`url(#${gradId})`} />

      {equipotentials && (
        <path
          d={equipotentials}
          fill="none"
          stroke={accentColor}
          strokeOpacity={isDark ? 0.22 : 0.18}
          strokeWidth={0.8}
          strokeDasharray="2.5 2.5"
        />
      )}

      {streamlines.map((d, idx) => (
        <path
          key={idx}
          d={d}
          fill="none"
          stroke={accentColor}
          strokeOpacity={isDark ? 0.62 : 0.56}
          strokeWidth={1.15}
          strokeLinecap="round"
        />
      ))}

      {charges.map((c, idx) => (
        <g key={idx} transform={`translate(${c.x.toFixed(1)}, ${c.y.toFixed(1)})`}>
          <circle
            r={6.5}
            fill={accentColor}
            fillOpacity={isDark ? 0.24 : 0.18}
          />
          <circle
            r={3.2}
            fill={c.q > 0 ? accentColor : "var(--background)"}
            stroke={accentColor}
            strokeWidth={1.4}
          />
        </g>
      ))}
    </svg>
  );
}
