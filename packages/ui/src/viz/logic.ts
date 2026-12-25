import { addDays, type Civil, diffDays, monthGrid, parseIso, startOfWeek, today, toIso } from '../calendar';

/** Default "days since" milestone ladder. */
export const DEFAULT_LADDER = [1, 3, 7, 14, 30, 60, 90, 180, 365, 730] as const;

export interface MilestoneProgress {
  /** Last milestone reached (0 when none). */
  previous: number;
  /** Next milestone, or null once the ladder is complete. */
  next: number | null;
  /** 0..1 between previous and next (1 when complete). */
  progress: number;
  remaining: number;
}

export function nextMilestone(days: number, ladder: readonly number[] = DEFAULT_LADDER): MilestoneProgress {
  const d = Math.max(0, days);
  const sorted = [...ladder].sort((a, b) => a - b);
  const previous = [...sorted].reverse().find((m) => m <= d) ?? 0;
  const next = sorted.find((m) => m > d) ?? null;
  if (next === null) return { previous, next, progress: 1, remaining: 0 };
  return { previous, next, progress: (d - previous) / (next - previous), remaining: next - d };
}

/** Quantise a value into 0..levels. 0 only for exactly zero; the rest spread over 1..levels. */
export function heatLevel(value: number, max: number, levels = 4): number {
  if (!(value > 0) || !(max > 0)) return 0;
  return Math.min(levels, Math.max(1, Math.ceil((value / max) * levels)));
}

export interface HeatCell {
  iso: string;
  col: number;
  row: number;
  future: boolean;
}

/** Week columns ending with the week that contains `end`, `weeks` of them (53 for a year). */
export function heatmapGrid(end: Civil, weeks = 53, weekStart: 0 | 1 = 1, now: Civil = today()): HeatCell[] {
  const lastWeekStart = startOfWeek(end, weekStart);
  const firstWeekStart = addDays(lastWeekStart, -(weeks - 1) * 7);
  const cells: HeatCell[] = [];
  for (let col = 0; col < weeks; col++) {
    for (let row = 0; row < 7; row++) {
      const c = addDays(firstWeekStart, col * 7 + row);
      cells.push({ iso: toIso(c), col, row, future: diffDays(c, end) > 0 || diffDays(c, now) > 0 });
    }
  }
  return cells;
}

/** Smooth path through points (Catmull-Rom to cubic Bezier). Values are plotted min..max top to bottom. */
export function sparkPath(
  values: readonly number[],
  width: number,
  height: number,
  pad = 3,
): { d: string; points: Array<[number, number]> } {
  const n = values.length;
  if (n === 0) return { d: '', points: [] };
  const lo = Math.min(...values);
  const hi = Math.max(...values);
  const span = hi - lo || 1;
  const pts: Array<[number, number]> = values.map((v, i) => [
    pad + (n === 1 ? (width - 2 * pad) / 2 : (i / (n - 1)) * (width - 2 * pad)),
    height - pad - ((v - lo) / span) * (height - 2 * pad),
  ]);
  if (n === 1) return { d: `M${pts[0]![0]} ${pts[0]![1]}`, points: pts };
  let d = `M${pts[0]![0].toFixed(2)} ${pts[0]![1].toFixed(2)}`;
  for (let i = 0; i < n - 1; i++) {
    const p0 = pts[i - 1] ?? pts[i]!;
    const p1 = pts[i]!;
    const p2 = pts[i + 1]!;
    const p3 = pts[i + 2] ?? p2;
    const t = 0.18;
    const c1: [number, number] = [p1[0] + (p2[0] - p0[0]) * t, p1[1] + (p2[1] - p0[1]) * t];
    const c2: [number, number] = [p2[0] - (p3[0] - p1[0]) * t, p2[1] - (p3[1] - p1[1]) * t];
    // keep control points inside the vertical range so smoothing never overshoots the data
    const clampY = (y: number) => Math.min(height - pad, Math.max(pad, y));
    d += `C${c1[0].toFixed(2)} ${clampY(c1[1]).toFixed(2)} ${c2[0].toFixed(2)} ${clampY(c2[1]).toFixed(2)} ${p2[0].toFixed(2)} ${p2[1].toFixed(2)}`;
  }
  return { d, points: pts };
}

/** Human "time since" for a number of days: 0 -> "today", 1 -> "1 d", 45 -> "6 w", 400 -> "1.1 y". */
export function sinceShort(days: number): { value: string; unit: 'd' | 'w' | 'mo' | 'y' } {
  if (days < 14) return { value: String(Math.max(0, Math.round(days))), unit: 'd' };
  if (days < 60) return { value: String(Math.round(days / 7)), unit: 'w' };
  if (days < 365) return { value: String(Math.round(days / 30.4)), unit: 'mo' };
  return { value: (Math.round((days / 365) * 10) / 10).toString(), unit: 'y' };
}

void parseIso;
void monthGrid;
