import { type Component, flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import BarChart from '../src/viz/BarChart.svelte';
import ColorSwatch from '../src/viz/ColorSwatch.svelte';
import { logCalendarCells, monthOf, shiftMonth } from '../src/viz/calendar-cells';
import DotProgress from '../src/viz/DotProgress.svelte';
import LogCalendar from '../src/viz/LogCalendar.svelte';
import { sparkPath } from '../src/viz/logic';
import StatTile from '../src/viz/StatTile.svelte';

const live: Array<() => void> = [];
// biome-ignore lint/suspicious/noExplicitAny: test helper accepts any component
function render(C: Component<any, any, any>, props: Record<string, unknown>) {
  const target = document.createElement('div');
  document.body.append(target);
  const inst = mount(C, { target, props } as never);
  flushSync();
  live.push(() => {
    unmount(inst);
    target.remove();
  });
  return {
    target,
    q: <T extends Element = HTMLElement>(s: string) => target.querySelector<T>(s)!,
    qa: (s: string) => [...target.querySelectorAll<HTMLElement>(s)],
  };
}
afterEach(() => {
  while (live.length) live.pop()?.();
});

describe('logCalendarCells', () => {
  const rows = logCalendarCells(
    '2026-12',
    ['2026-12-03', '2026-12-03', '2026-12-16'],
    '2026-12-23',
    '2026-12-19',
    1,
  );
  const flat = rows.flat();
  it('covers the month in full weeks starting on Monday', () => {
    expect(rows.every((r) => r.length === 7)).toBe(true);
    expect(rows[0]![0]!.iso).toBe('2026-11-30'); // 1 Dec 2026 is a Tuesday
    expect(flat.filter((c) => c.inMonth)).toHaveLength(31);
  });
  it('flags logged, today, expected and future days', () => {
    const by = (iso: string) => flat.find((c) => c.iso === iso)!;
    expect(by('2026-12-03')).toMatchObject({ logged: true, count: 2 });
    expect(by('2026-12-16').logged).toBe(true);
    expect(by('2026-12-19')).toMatchObject({ today: true, future: false });
    expect(by('2026-12-23')).toMatchObject({ expected: true, future: true });
    expect(by('2026-12-05').logged).toBe(false);
  });
  it('accepts a date -> count map and weeks starting on Sunday', () => {
    const r = logCalendarCells('2026-12', { '2026-12-01': 3 }, null, '2026-12-19', 0).flat();
    expect(r[0]!.iso).toBe('2026-11-29');
    expect(r.find((c) => c.iso === '2026-12-01')!.count).toBe(3);
  });
  it('shifts and reads months', () => {
    expect(shiftMonth('2026-12', 1)).toBe('2027-01');
    expect(shiftMonth('2026-01', -1)).toBe('2025-12');
    expect(monthOf('2026-02-30')).toBeNull();
    expect(monthOf('2026-02-10')).toBe('2026-02');
  });
  it('returns nothing for a bad month', () => {
    expect(logCalendarCells('nope', [], null, '2026-12-19')).toEqual([]);
  });
});

describe('LogCalendar', () => {
  it('shows the month, marks logged days and moves with the arrows', () => {
    const onselect = vi.fn();
    const { q, qa } = render(LogCalendar, {
      month: '2026-12',
      marks: ['2026-12-10'],
      expected: '2026-12-23',
      today: '2026-12-19',
      locale: 'en',
      onselect,
    });
    expect(q('h3').textContent?.toLowerCase()).toContain('december');
    expect(qa('.day[data-logged]')).toHaveLength(1);
    expect(qa('.day[data-expected]')).toHaveLength(1);
    expect(qa('.day[data-today]')).toHaveLength(1);
    const day = qa('button.day').find((b) => b.textContent === '10')!;
    day.click();
    expect(onselect).toHaveBeenCalledWith('2026-12-10');
    // future days are not buttons
    expect(qa('button.day').some((b) => b.textContent === '25')).toBe(false);
    qa('.hd button')[1]!.click();
    flushSync();
    expect(q('h3').textContent?.toLowerCase()).toContain('january');
  });
});

describe('BarChart', () => {
  it('scales bars to the largest value and describes itself', () => {
    const { q, qa } = render(BarChart, {
      bars: [{ value: 5 }, { value: 10 }],
      label: 'Chart',
      height: 142,
      unit: 'd',
    });
    expect(q('caption').textContent).toBe('Chart');
    expect(qa('tbody td').map((t) => t.textContent)).toEqual(['5 d', '10 d']);
    expect(q('.plot').getAttribute('role')).toBe('group');
    const f = qa('.col').map((c) => Number(c.style.getPropertyValue('--f')));
    expect(f).toEqual([0.5, 1]);
  });
  it('draws the rhythm line above the plot baseline and hides values on dense charts', () => {
    const { q, qa } = render(BarChart, {
      bars: Array.from({ length: 16 }, (_, i) => ({ value: i + 1 })),
      line: 8,
      lineLabel: '8 d',
      label: 'x',
      height: 140,
    });
    expect(q('.lg').textContent).toBe('8 d');
    expect(q('.ln')).not.toBeNull();
    expect(qa('.v b')).toHaveLength(0);
  });
});

describe('StatTile, DotProgress, ColorSwatch', () => {
  it('StatTile renders numbers with an accessible value and strings as is', () => {
    const a = render(StatTile, { label: 'Best', value: 41, unit: 'days' });
    expect(a.q('.sr-only').textContent).toBe('41 days');
    const b = render(StatTile, { label: 'Month', value: '12/30', tone: 'tertiary' });
    expect(b.q('.val b').textContent).toBe('12/30');
    expect(b.q('.st').dataset.tone).toBe('tertiary');
  });
  it('DotProgress fills the first N dots and exposes a label', () => {
    const { q, qa } = render(DotProgress, { value: 2, total: 3, label: '2 of 3' });
    expect(qa('.d')).toHaveLength(3);
    expect(qa('.d.on')).toHaveLength(2);
    expect(q('[role=img]').getAttribute('aria-label')).toBe('2 of 3');
  });
  it('ColorSwatch is a pressed toggle and chooses a readable check colour', () => {
    const onclick = vi.fn();
    const dark = render(ColorSwatch, { hex: '#1f1f7a', label: 'Night', selected: true, onclick });
    const light = render(ColorSwatch, { hex: '#f5e663', label: 'Lemon' });
    expect(dark.q('button').getAttribute('aria-pressed')).toBe('true');
    expect(dark.q('button').style.getPropertyValue('--cs-ink')).toBe('#ffffff');
    expect(light.q('button').style.getPropertyValue('--cs-ink')).toBe('#1b1b1f');
    dark.q('button').click();
    expect(onclick).toHaveBeenCalled();
  });
});

