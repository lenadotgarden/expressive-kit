import { describe, expect, it } from 'vitest';
import { isUuid, uuidv7 } from '../src/ids';
import { civilDate, nextDayBoundary, tzOffsetMinutes } from '../src/time';

describe('time', () => {
  it('reads DST aware offsets from Intl', () => {
    expect(tzOffsetMinutes(Date.UTC(2026, 0, 15, 12), 'Europe/Paris')).toBe(60);
    expect(tzOffsetMinutes(Date.UTC(2026, 6, 15, 12), 'Europe/Paris')).toBe(120);
    expect(tzOffsetMinutes(Date.UTC(2026, 6, 15, 12), 'America/New_York')).toBe(-240);
    expect(tzOffsetMinutes(Date.UTC(2026, 6, 15, 12), 'Asia/Kolkata')).toBe(330);
    expect(tzOffsetMinutes(Date.UTC(2026, 6, 15, 12), 'UTC')).toBe(0);
  });

  it('finds the next day boundary, with day start hour and across DST', () => {
    const tz = 'Europe/Paris';
    // 2026-12-19 22:00 UTC = 23:00 Paris -> next midnight Paris = 23:00 UTC
    expect(nextDayBoundary(Date.UTC(2026, 11, 19, 22), 0, tz)).toBe(Date.UTC(2026, 11, 19, 23));
    // with day start 4: boundary is 04:00 Paris = 03:00 UTC on the 20th
    expect(nextDayBoundary(Date.UTC(2026, 11, 19, 22), 4, tz)).toBe(Date.UTC(2026, 11, 20, 3));
    // spring forward 2026-03-29 (02:00 -> 03:00): from the 28th evening, midnight Paris = 23:00 UTC (CET)
    expect(nextDayBoundary(Date.UTC(2026, 2, 28, 12), 0, tz)).toBe(Date.UTC(2026, 2, 28, 23));
    // the day after, the boundary is in CEST: midnight Paris = 22:00 UTC
    expect(nextDayBoundary(Date.UTC(2026, 2, 29, 12), 0, tz)).toBe(Date.UTC(2026, 2, 29, 22));
    expect(civilDate(Date.UTC(2026, 11, 19, 23), 60)).toBe('2026-12-20');
  });
});

describe('uuidv7', () => {
  it('has the right shape, version, variant and sorts by time', () => {
    const a = uuidv7(1_797_681_600_000);
    const b = uuidv7(1_797_681_600_001);
    expect(isUuid(a)).toBe(true);
    expect(a[14]).toBe('7');
    expect('89ab').toContain(a[19]);
    expect(a < b).toBe(true);
    expect(new Set(Array.from({ length: 1000 }, () => uuidv7())).size).toBe(1000);
  });
});
