import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import IconButton from '../src/components/IconButton.svelte';
import Menu from '../src/components/Menu.svelte';
import NavigationRail from '../src/components/NavigationRail.svelte';
import SwipeRow from '../src/components/SwipeRow.svelte';
import { DEFAULT_UI_LABELS, setUiLabels, uiLabels } from '../src/labels.svelte';
import Heatmap from '../src/viz/Heatmap.svelte';
import LogCalendar from '../src/viz/LogCalendar.svelte';

const live: Array<() => void> = [];
// biome-ignore lint/suspicious/noExplicitAny: test helper accepts any component
function render(C: any, props: Record<string, unknown>) {
  const target = document.createElement('div');
  document.body.append(target);
  const inst = mount(C, { target, props } as never);
  flushSync();
  live.push(() => {
    unmount(inst);
    target.remove();
  });
  return target;
}
afterEach(() => {
  for (const f of live.splice(0)) f();
  setUiLabels({ ...DEFAULT_UI_LABELS });
});

describe('translated accessible names', () => {
  it('built-in strings follow setUiLabels (rail toggle, menu name, heatmap legend, calendar steppers)', () => {
    setUiLabels({
      expandNav: 'Déplier la navigation',
      menu: 'Menu principal',
      less: 'Moins',
      more: 'Plus',
      prevMonth: 'Mois précédent',
    });
    const rail = render(NavigationRail, {
      items: [{ id: 'a', label: 'A', icon: 'today', href: '/' }],
      value: 'a',
    });
    expect(rail.querySelector('button')!.getAttribute('aria-label')).toBe('Déplier la navigation');
    const menu = render(Menu, { open: false, items: [{ label: 'x' }] });
    expect(menu.querySelector('[role=menu]')!.getAttribute('aria-label')).toBe('Menu principal');
    const hm = render(Heatmap, { data: {}, end: '2026-12-19', weeks: 8 });
    expect(hm.querySelector('.legend')!.textContent).toContain('Moins');
    expect(hm.querySelector('.legend')!.textContent).toContain('Plus');
    const cal = render(LogCalendar, { month: '2026-12', marks: [], today: '2026-12-19' });
    expect(cal.querySelector('button')!.getAttribute('aria-label')).toBe('Mois précédent');
    expect(uiLabels.expandNav).toBe('Déplier la navigation');
  });
  it('no component announces the English defaults once the app has set its labels', () => {
    const fr = Object.fromEntries(Object.keys(DEFAULT_UI_LABELS).map((k) => [k, `fr-${k}`]));
    setUiLabels(fr);
    const btn = render(IconButton, { icon: 'close', label: 'Fermer' });
    expect(btn.querySelector('button')!.getAttribute('aria-label')).toBe('Fermer');
    const rail = render(NavigationRail, {
      items: [{ id: 'a', label: 'A', icon: 'today', href: '/' }],
      value: 'a',
    });
    expect(rail.innerHTML).not.toMatch(/Expand navigation|Collapse navigation/);
    expect(rail.querySelector('nav')!.getAttribute('aria-label')).toBe('fr-primaryNav');
  });
});

describe('heatmap and calendar grids are one tab stop with arrow navigation', () => {
  it('Heatmap: role=grid, a single tabbable cell, arrows move it', () => {
    const el = render(Heatmap, { data: { '2026-12-18': 1 }, end: '2026-12-19', weeks: 10, weekStart: 1 });
    expect(el.querySelector('[role=grid]')).not.toBeNull();
    const cells = [...el.querySelectorAll<HTMLButtonElement>('button.cell')];
    expect(cells.length).toBeGreaterThan(50);
    const stops = cells.filter((c) => c.tabIndex === 0);
    expect(stops).toHaveLength(1);
    const start = stops[0]!;
    start.focus();
    const col = Number(start.dataset.col);
    start.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    return Promise.resolve().then(() => {
      flushSync();
      const now = el.querySelector<HTMLButtonElement>('button.cell[tabindex="0"]')!;
      expect(Number(now.dataset.col)).toBe(col - 1);
    });
  });
  it('LogCalendar: one tab stop for the whole month', () => {
    const el = render(LogCalendar, {
      month: '2026-12',
      marks: ['2026-12-10'],
      today: '2026-12-19',
      onselect: () => {},
    });
    const days = [...el.querySelectorAll<HTMLButtonElement>('button.day')];
    expect(days.length).toBeGreaterThan(15);
    expect(days.filter((d) => d.tabIndex === 0)).toHaveLength(1);
    expect(days.find((d) => d.tabIndex === 0)!.dataset.iso).toBe('2026-12-19');
  });
});

describe('swipe reveal shows what the swipe does', () => {
  it('draws the action label and a glyph inside the revealed field', () => {
    const el = render(SwipeRow, {
      startAction: { icon: 'skip_next', label: 'Pas cette fois', tone: 'secondary', onaction: () => {} },
      children: (anchor: Comment) => {
        const s = document.createElement('span');
        s.textContent = 'row';
        anchor.before(s);
      },
    });
    const sw = el.querySelector<HTMLElement>('.sw')!;
    sw.setPointerCapture = () => {};
    Object.defineProperty(sw, 'clientWidth', { value: 360 });
    sw.dispatchEvent(new MouseEvent('pointerdown', { clientX: 10, clientY: 10, bubbles: true, button: 0 }));
    sw.dispatchEvent(new MouseEvent('pointermove', { clientX: 70, clientY: 10, bubbles: true }));
    flushSync();
    const rl = el.querySelector('.rl');
    expect(rl?.textContent).toBe('Pas cette fois');
    expect(el.querySelector('.reveal .icon')?.textContent).toBe('skip_next');
  });
});
