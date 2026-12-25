const DAY_MS = 86_400_000;
const HOUR_MS = 3_600_000;

/** The device time zone (IANA name) according to Intl. */
export function deviceTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch {
    return 'UTC';
  }
}

const fmtCache = new Map<string, Intl.DateTimeFormat>();

/**
 * UTC offset in minutes (east positive) of `timeZone` at the instant `ms`. DST aware because it is read
 * from Intl for that very instant; the core stores the offset with each fact so history is never rewritten.
 */
export function tzOffsetMinutes(ms: number, timeZone: string = deviceTimeZone()): number {
  let f = fmtCache.get(timeZone);
  if (!f) {
    try {
      f = new Intl.DateTimeFormat('en-US', {
        timeZone,
        hourCycle: 'h23',
        year: 'numeric',
        month: 'numeric',
        day: 'numeric',
        hour: 'numeric',
        minute: 'numeric',
        second: 'numeric',
      });
    } catch {
      return -new Date(ms).getTimezoneOffset();
    }
    fmtCache.set(timeZone, f);
  }
  const p: Record<string, number> = {};
  for (const part of f.formatToParts(new Date(ms))) {
    if (part.type !== 'literal') p[part.type] = Number(part.value);
  }
  const asUtc = Date.UTC(p.year!, p.month! - 1, p.day!, p.hour! % 24, p.minute!, p.second!);
  const real = Math.floor(ms / 1000) * 1000;
  return Math.round((asUtc - real) / 60_000);
}

/**
 * The next instant at which the "day" changes: local midnight plus `dayStartHour`.
 * Used to refresh Today at rollover.
 */
export function nextDayBoundary(
  nowMs: number,
  dayStartHour: number,
  timeZone: string = deviceTimeZone(),
): number {
  const shift = dayStartHour * HOUR_MS;
  const off = tzOffsetMinutes(nowMs, timeZone) * 60_000;
  const local = nowMs + off - shift;
  let next = (Math.floor(local / DAY_MS) + 1) * DAY_MS + shift - off;
  // The offset may differ at the boundary (DST): recompute once with the offset in force there.
  const off2 = tzOffsetMinutes(next, timeZone) * 60_000;
  if (off2 !== off) next += off - off2;
  return next <= nowMs ? nowMs + 60_000 : next;
}

/** `YYYY-MM-DD` of an instant in a fixed UTC offset (no day-start logic; use `Engine.today` for that). */
export function civilDate(ms: number, tzOffsetMin: number): string {
  return new Date(ms + tzOffsetMin * 60_000).toISOString().slice(0, 10);
}
