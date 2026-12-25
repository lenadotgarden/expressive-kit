import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import BarChart from '../src/viz/BarChart.svelte';

// jsdom has no ResizeObserver (bind:clientWidth needs one): a silent stand-in, widths stay 0 and charts use their fallbacks
if (!('ResizeObserver' in globalThis)) {
  (globalThis as unknown as { ResizeObserver: unknown }).ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}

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
});

const key = (el: Element, k: string) => {
  el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  flushSync();
};

describe('BarChart', () => {
  const bars = [
    { value: 7, label: 'a', name: 'First' },
    { value: 12, label: 'b', name: 'Second' },
    { value: 31, label: 'c', name: 'Third', tone: 'active' as const },
  ];

  it('has a text alternative: a table with one row per bar, plus a header row', () => {
    const el = render(BarChart, { bars, label: 'Gaps', unit: 'd', strings: { item: 'Gap', value: 'Days' } });
    const rows = el.querySelectorAll('table tr');
    expect(rows.length).toBe(4);
    expect(el.querySelector('table caption')!.textContent).toBe('Gaps');
    expect(rows[1]!.textContent).toContain('First');
    expect(rows[1]!.textContent).toContain('7 d');
    expect(rows[0]!.textContent).toContain('Gap');
    expect(rows[0]!.textContent).toContain('Days');
  });

  it('the plot is one focusable group: focus shows the newest value, arrows move, Escape clears', () => {
    const el = render(BarChart, { bars, label: 'Gaps', unit: 'd' });
    const plot = el.querySelector<HTMLElement>('.plot')!;
    expect(plot.getAttribute('role')).toBe('group');
    expect(plot.tabIndex).toBe(0);
    expect(el.querySelector('.tip')).toBeNull();
    plot.dispatchEvent(new FocusEvent('focus'));
    flushSync();
    expect(el.querySelector('.tip')!.textContent).toBe('Third: 31 d');
    key(plot, 'ArrowLeft');
    expect(el.querySelector('.tip')!.textContent).toBe('Second: 12 d');
    key(plot, 'Home');
    expect(el.querySelector('.tip')!.textContent).toBe('First: 7 d');
    key(plot, 'ArrowLeft');
    expect(el.querySelector('.tip')!.textContent).toBe('First: 7 d'); // clamped
    key(plot, 'Escape');
    expect(el.querySelector('.tip')).toBeNull();
    // the live region announces the active value
    plot.dispatchEvent(new FocusEvent('focus'));
    flushSync();
    expect(el.querySelector('[aria-live=polite]')!.textContent).toBe('Third: 31 d');
  });

  it('a tooltip text can be customised', () => {
    const el = render(BarChart, {
      bars,
      label: 'x',
      describe: (b: { value: number }, i: number) => `#${i}=${b.value}`,
    });
    const plot = el.querySelector<HTMLElement>('.plot')!;
    key(plot, 'End');
    expect(el.querySelector('.tip')!.textContent).toBe('#2=31');
  });

  it('inside a button (interactive=false) it is silent: hidden, unfocusable, no table', () => {
    const el = render(BarChart, { bars, label: 'x', interactive: false });
    const plot = el.querySelector<HTMLElement>('.plot')!;
    expect(plot.getAttribute('aria-hidden')).toBe('true');
    expect(plot.hasAttribute('tabindex')).toBe(false);
    expect(el.querySelector('table')).toBeNull();
  });

});

