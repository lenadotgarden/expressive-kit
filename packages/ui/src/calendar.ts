/** Civil-date helpers on ISO strings (YYYY-MM-DD). No time zones involved: pure calendar arithmetic. */
export interface Civil {
  y: number;
  m: number; // 1-12
  d: number;
}

export function parseIso(iso: string): Civil | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return null;
  const c = { y: Number(m[1]), m: Number(m[2]), d: Number(m[3]) };
  return daysInMonth(c.y, c.m) >= c.d && c.m >= 1 && c.m <= 12 && c.d >= 1 ? c : null;
}

export const pad = (n: number, w = 2): string => String(n).padStart(w, '0');
export const toIso = ({ y, m, d }: Civil): string => `${pad(y, 4)}-${pad(m)}-${pad(d)}`;
export const daysInMonth = (y: number, m: number): number => new Date(Date.UTC(y, m, 0)).getUTCDate();

/** 0 = Sunday ... 6 = Saturday */
export const weekday = ({ y, m, d }: Civil): number => new Date(Date.UTC(y, m - 1, d)).getUTCDay();

export function addDays(c: Civil, n: number): Civil {
  const t = new Date(Date.UTC(c.y, c.m - 1, c.d + n));
  return { y: t.getUTCFullYear(), m: t.getUTCMonth() + 1, d: t.getUTCDate() };
}

export function addMonths(c: Civil, n: number): Civil {
  const total = c.y * 12 + (c.m - 1) + n;
  const y = Math.floor(total / 12);
  const m = (total % 12) + 1;
  return { y, m, d: Math.min(c.d, daysInMonth(y, m)) };
}

export const compare = (a: Civil, b: Civil): number => a.y - b.y || a.m - b.m || a.d - b.d;
export const diffDays = (a: Civil, b: Civil): number =>
  Math.round((Date.UTC(a.y, a.m - 1, a.d) - Date.UTC(b.y, b.m - 1, b.d)) / 86400000);

/** Rows of 7 civil dates covering the month (leading/trailing days from neighbours), week starting on `weekStart`. */
export function monthGrid(y: number, m: number, weekStart = 1): Civil[][] {
  const first = { y, m, d: 1 };
  const lead = (weekday(first) - weekStart + 7) % 7;
  const start = addDays(first, -lead);
  const rows: Civil[][] = [];
  const total = Math.ceil((lead + daysInMonth(y, m)) / 7);
  for (let r = 0; r < total; r++) rows.push(Array.from({ length: 7 }, (_, i) => addDays(start, r * 7 + i)));
  return rows;
}

/** Start of the week containing `c`. */
export const startOfWeek = (c: Civil, weekStart = 1): Civil =>
  addDays(c, -((weekday(c) - weekStart + 7) % 7));

/** Today as a civil date in the local zone (callers may inject a clock in tests). */
export function today(now: Date = new Date()): Civil {
  return { y: now.getFullYear(), m: now.getMonth() + 1, d: now.getDate() };
}
