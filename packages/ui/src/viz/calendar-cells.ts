import { type Civil, monthGrid, parseIso, toIso } from '../calendar';

export interface LogCell {
  iso: string;
  day: number;
  /** Belongs to the shown month (false for the leading/trailing neighbours). */
  inMonth: boolean;
  logged: boolean;
  /** How many logs fell on the day (same-day logs are one occurrence for the rhythm, still counted here). */
  count: number;
  today: boolean;
  expected: boolean;
  future: boolean;
}

/** Cells of a month for `LogCalendar`: rows of 7, flags for logged / today / expected / future. */
export function logCalendarCells(
  month: string,
  marks: readonly string[] | Readonly<Record<string, number>>,
  expected: string | null | undefined,
  today: string,
  weekStart: 0 | 1 = 1,
): LogCell[][] {
  const m = /^(\d{4})-(\d{2})$/.exec(month);
  if (!m) return [];
  const counts: Record<string, number> = {};
  if (Array.isArray(marks)) for (const d of marks) counts[d] = (counts[d] ?? 0) + 1;
  else Object.assign(counts, marks);
  const rows = monthGrid(Number(m[1]), Number(m[2]), weekStart);
  return rows.map((row: Civil[]) =>
    row.map((c) => {
      const iso = toIso(c);
      return {
        iso,
        day: c.d,
        inMonth: c.m === Number(m[2]),
        logged: (counts[iso] ?? 0) > 0,
        count: counts[iso] ?? 0,
        today: iso === today,
        expected: iso === expected,
        future: iso > today,
      };
    }),
  );
}

/** `YYYY-MM` of an ISO date, or null. */
export const monthOf = (iso: string): string | null => (parseIso(iso) ? iso.slice(0, 7) : null);

/** Shift a `YYYY-MM` month by `n` months. */
export function shiftMonth(month: string, n: number): string {
  const [y, m] = month.split('-').map(Number) as [number, number];
  const total = y * 12 + (m - 1) + n;
  return `${String(Math.floor(total / 12)).padStart(4, '0')}-${String((total % 12) + 1).padStart(2, '0')}`;
}
