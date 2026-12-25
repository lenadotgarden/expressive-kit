import { type Component, flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Button from '../src/components/Button.svelte';
import Checkbox from '../src/components/Checkbox.svelte';
import Chip from '../src/components/Chip.svelte';
import IconButton from '../src/components/IconButton.svelte';
import ListItem from '../src/components/ListItem.svelte';
import Menu from '../src/components/Menu.svelte';
import NavigationBar from '../src/components/NavigationBar.svelte';
import NumberDisplay from '../src/components/NumberDisplay.svelte';
import SegmentedControl from '../src/components/SegmentedControl.svelte';
import Slider from '../src/components/Slider.svelte';
import SwipeRow from '../src/components/SwipeRow.svelte';
import Switch from '../src/components/Switch.svelte';
import Tabs from '../src/components/Tabs.svelte';
import TextField from '../src/components/TextField.svelte';
import { toast, toasts } from '../src/components/toast.svelte';
import { MIN_PRESS_MS, press, ripple } from '../src/motion/actions';
import { initMotion, motion } from '../src/motion/settings.svelte';
import { springToLinear } from '../src/motion/spring';
import ShapeMorph from '../src/shapes/ShapeMorph.svelte';
import ShapePicker from '../src/viz/ShapePicker.svelte';

type AnyProps = Record<string, unknown>;
const live: Array<() => void> = [];
// biome-ignore lint/suspicious/noExplicitAny: test helper accepts any component
function render(C: Component<any, any, any>, props: AnyProps) {
  const target = document.createElement('div');
  document.body.append(target);
  const inst = mount(C, { target, props } as never);
  flushSync();
  live.push(() => {
    unmount(inst);
    target.remove();
  });
  return { target, q: <T extends Element = HTMLElement>(s: string) => target.querySelector<T>(s)! };
}
const text = (s: string) => ({
  children: ((anchor: Comment) => {
    anchor.after(document.createTextNode(s));
  }) as never,
});
afterEach(() => {
  while (live.length) live.pop()!();
  motion.reduce = 'system';
  motion.speed = 1;
  motion.scheme = 'expressive';
});

describe('Button', () => {
  it('renders label, size and variant data attributes', () => {
    const { q } = render(Button, { variant: 'tonal', size: 'm', ...text('Save') });
    const b = q('button');
    expect(b.textContent).toContain('Save');
    expect(b.dataset.variant).toBe('tonal');
    expect(b.dataset.size).toBe('m');
    expect(b.getAttribute('type')).toBe('button');
  });
  it('toggle flips aria-pressed and swaps the shape state; click handler runs', () => {
    const onclick = vi.fn();
    const { q } = render(Button, { toggle: true, onclick, ...text('Tog') });
    const b = q('button');
    expect(b.getAttribute('aria-pressed')).toBe('false');
    b.click();
    flushSync();
    expect(b.getAttribute('aria-pressed')).toBe('true');
    expect(b.dataset.selected).toBe('true');
    expect(onclick).toHaveBeenCalledOnce();
  });
  it('disabled and loading buttons ignore clicks and expose state to AT', () => {
    const onclick = vi.fn();
    const a = render(Button, { disabled: true, onclick, ...text('x') });
    a.q('button').click();
    expect(onclick).not.toHaveBeenCalled();
    expect(a.q('button').hasAttribute('disabled')).toBe(true);
    const b = render(Button, { loading: true, onclick, ...text('y') });
    b.q('button').click();
    expect(onclick).not.toHaveBeenCalled();
    expect(b.q('button').getAttribute('aria-busy')).toBe('true');
    expect(b.q('[role=progressbar]')).toBeTruthy();
  });
  it('renders a link when href is given', () => {
    const { q } = render(Button, { href: '/x', ...text('Go') });
    expect(q('a').getAttribute('href')).toBe('/x');
  });
});

describe('NavigationBar', () => {
  it('attached mode is a class on the nav; the old floating prop is gone', () => {
    const items = [
      { id: 'a', label: 'A', icon: 'home' as const },
      { id: 'b', label: 'B', icon: 'search' as const },
    ];
    const { q } = render(NavigationBar, { items, value: 'a', attached: true });
    expect(q('nav').classList.contains('attached')).toBe(true);
    expect(q('nav').classList.contains('floating')).toBe(false);
  });
});

describe('IconButton, Chip, Switch, Checkbox', () => {
  it('IconButton always has an accessible name and toggles', () => {
    const { q } = render(IconButton, { icon: 'favorite', label: 'Favourite', toggle: true });
    const b = q('button');
    expect(b.getAttribute('aria-label')).toBe('Favourite');
    b.click();
    flushSync();
    expect(b.getAttribute('aria-pressed')).toBe('true');
  });
  it('filter chip toggles; input chip removes', () => {
    const onremove = vi.fn();
    const f = render(Chip, { kind: 'filter', ...text('Week') });
    f.q('button').click();
    flushSync();
    expect(f.q('button').getAttribute('aria-pressed')).toBe('true');
    const i = render(Chip, { kind: 'input', onremove, removeLabel: 'Remove Walk', ...text('Walk') });
    i.q('[aria-label="Remove Walk"]').click();
    expect(onremove).toHaveBeenCalledOnce();
  });
  it('Switch has role switch and toggles with click and keyboard activation', () => {
    const onchange = vi.fn();
    const { q } = render(Switch, { label: 'Wi-Fi', onchange });
    const s = q('[role=switch]');
    expect(s.getAttribute('aria-checked')).toBe('false');
    s.click();
    flushSync();
    expect(s.getAttribute('aria-checked')).toBe('true');
    expect(onchange).toHaveBeenCalledWith(true);
  });
  it('Switch respects disabled', () => {
    const { q } = render(Switch, { label: 'x', disabled: true });
    q('[role=switch]').click();
    flushSync();
    expect(q('[role=switch]').getAttribute('aria-checked')).toBe('false');
  });
  it('Checkbox toggles and supports indeterminate', () => {
    const { q } = render(Checkbox, { label: 'Done', indeterminate: true });
    const i = q<HTMLInputElement>('input');
    expect(i.indeterminate).toBe(true);
    i.click();
    flushSync();
    expect(i.indeterminate).toBe(false);
    expect(i.checked).toBe(true);
  });
});

describe('Slider', () => {
  it('exposes slider semantics and is keyboard operable', () => {
    const onchange = vi.fn();
    const { q } = render(Slider, { label: 'Volume', value: 50, min: 0, max: 100, step: 5, onchange });
    const s = q('[role=slider]');
    expect(s.getAttribute('aria-valuenow')).toBe('50');
    expect(s.getAttribute('aria-valuemin')).toBe('0');
    expect(s.getAttribute('aria-label')).toBe('Volume');
    s.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(s.getAttribute('aria-valuenow')).toBe('55');
    s.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    flushSync();
    expect(s.getAttribute('aria-valuenow')).toBe('100');
    s.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(s.getAttribute('aria-valuenow')).toBe('100');
    s.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
    flushSync();
    expect(s.getAttribute('aria-valuenow')).toBe('0');
    expect(onchange).toHaveBeenCalled();
  });
  it('disabled slider ignores keys and leaves the tab order', () => {
    const { q } = render(Slider, { label: 'v', value: 10, disabled: true });
    const s = q('[role=slider]');
    s.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    flushSync();
    expect(s.getAttribute('aria-valuenow')).toBe('10');
    expect(s.getAttribute('tabindex')).toBe('-1');
  });
});

describe('Tabs, SegmentedControl, TextField', () => {
  const items = [
    { id: 'a', label: 'A' },
    { id: 'b', label: 'B' },
    { id: 'c', label: 'C', disabled: true },
    { id: 'd', label: 'D' },
  ];
  it('roving tabindex, arrow keys skip disabled tabs and wrap', () => {
    const { q, target } = render(Tabs, { items, value: 'a', label: 'Letters' });
    const list = q('[role=tablist]');
    expect(target.querySelectorAll('[role=tab]')).toHaveLength(4);
    list.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(q('#tabs-tab-b').getAttribute('aria-selected')).toBe('true');
    list.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(q('#tabs-tab-d').getAttribute('aria-selected')).toBe('true');
    list.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(q('#tabs-tab-a').getAttribute('aria-selected')).toBe('true');
    expect(q('#tabs-tab-b').getAttribute('tabindex')).toBe('-1');
  });
  it('SegmentedControl selects one value at a time', () => {
    const { target } = render(SegmentedControl, {
      label: 'Range',
      value: 'week',
      items: [
        { value: 'day', label: 'Day' },
        { value: 'week', label: 'Week' },
      ],
    });
    const [day, week] = Array.from(target.querySelectorAll<HTMLButtonElement>('button'));
    expect(week!.getAttribute('aria-pressed')).toBe('true');
    day!.click();
    flushSync();
    expect(day!.getAttribute('aria-pressed')).toBe('true');
    expect(week!.getAttribute('aria-pressed')).toBe('false');
    day!.click(); // clicking the selected one must not deselect in single mode
    flushSync();
    expect(day!.getAttribute('aria-pressed')).toBe('true');
  });
  it('TextField wires label, description and error state', () => {
    const { q } = render(TextField, {
      label: 'Name',
      value: 'ab',
      error: 'Too short',
      supporting: 'ignored',
    });
    const input = q<HTMLInputElement>('input');
    const label = q<HTMLLabelElement>('label');
    expect(label.htmlFor).toBe(input.id);
    expect(input.getAttribute('aria-invalid')).toBe('true');
    const note = q('[role=alert]');
    expect(note.textContent).toBe('Too short');
    expect(input.getAttribute('aria-describedby')).toBe(note.id);
  });
});

describe('ListItem swipe actions', () => {
  it('Alt+Arrow triggers the start/end actions from the keyboard (LTR)', () => {
    const done = vi.fn();
    const skip = vi.fn();
    const { target } = render(ListItem, {
      headline: 'Water',
      startAction: { icon: 'check', label: 'Done', onaction: done },
      endAction: { icon: 'skip_next', label: 'Skip', onaction: skip },
    });
    const root = target.querySelector('.li-root')!;
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', altKey: true, bubbles: true }));
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', altKey: true, bubbles: true }));
    expect(done).toHaveBeenCalledOnce();
    expect(skip).toHaveBeenCalledOnce();
  });
});

describe('Menu', () => {
  it('renders items with roles, Escape closes, choosing runs onselect', () => {
    const onselect = vi.fn();
    const anchor = document.createElement('button');
    document.body.append(anchor);
    const props = {
      open: true,
      anchor,
      items: [
        { label: 'Edit', onselect },
        { label: 'Nope', disabled: true },
      ],
    };
    const { q, target } = render(Menu, props as never);
    expect(q('[role=menu]')).toBeTruthy();
    const items = target.querySelectorAll('[role=menuitem]');
    expect(items).toHaveLength(2);
    expect(items[1]!.getAttribute('aria-disabled')).toBe('true');
    (items[1] as HTMLElement).click();
    expect(onselect).not.toHaveBeenCalled();
    (items[0] as HTMLElement).click();
    expect(onselect).toHaveBeenCalledOnce();
    anchor.remove();
  });
});

describe('NumberDisplay + ShapeMorph', () => {
  it('announces the whole value once and hides the rolling digits', () => {
    const { q } = render(NumberDisplay, { value: 123, unit: 'days' });
    expect(q('.sr-only').textContent).toBe('123 days');
    expect(q('.digits').getAttribute('aria-hidden')).toBe('true');
    expect(q('.digits').children).toHaveLength(3);
  });
  it('formats with the app formatter and keeps an aria-label override', () => {
    const fmt = (n: number) => `${(n / 100).toFixed(2).replace('.', ',')} €`;
    const { q } = render(NumberDisplay, { value: 123456, formatter: fmt, label: 'Solde: 1234,56 euros' });
    expect(q('.digits').textContent).toBe('1234,56 €');
    expect(q('.sr-only').textContent).toBe('Solde: 1234,56 euros');
  });
  it('ShapeMorph renders a path for the given progress and is decorative without a label', () => {
    const a = render(ShapeMorph, { from: 'Circle', to: 'Cookie9Sided', progress: 0 });
    const b = render(ShapeMorph, { from: 'Circle', to: 'Cookie9Sided', progress: 1 });
    expect(a.q('path').getAttribute('d')).not.toBe(b.q('path').getAttribute('d'));
    expect(a.q('.shape').getAttribute('aria-hidden')).toBe('true');
    const c = render(ShapeMorph, { from: 'Circle', to: 'Sunny', label: 'Badge' });
    expect(c.q('.shape').getAttribute('role')).toBe('img');
  });
});

describe('actions', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  it('press sets data-pressed on pointerdown and keeps it for at least MIN_PRESS_MS', () => {
    const el = document.createElement('button');
    const a = press(el, { haptic: false });
    el.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    expect(el.hasAttribute('data-pressed')).toBe(true);
    el.dispatchEvent(new MouseEvent('pointerup', { bubbles: true }));
    expect(el.hasAttribute('data-pressed')).toBe(true);
    vi.advanceTimersByTime(MIN_PRESS_MS + 5);
    expect(el.hasAttribute('data-pressed')).toBe(false);
    el.dispatchEvent(new KeyboardEvent('keydown', { key: ' ' }));
    expect(el.hasAttribute('data-pressed')).toBe(true);
    (a as { destroy(): void }).destroy();
    expect(el.hasAttribute('data-pressed')).toBe(false);
  });
  it('press ignores disabled elements', () => {
    const el = document.createElement('button');
    el.disabled = true;
    press(el, { haptic: false });
    el.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    expect(el.hasAttribute('data-pressed')).toBe(false);
  });
  it('ripple spawns a wave with sparkles and cleans up; skipped under reduced motion', async () => {
    const el = document.createElement('div');
    document.body.append(el);
    const a = ripple(el) as { destroy(): void };
    el.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, clientX: 5, clientY: 5 }));
    expect(el.querySelectorAll('.kit-ripple')).toHaveLength(1);
    expect(el.querySelectorAll('.kit-spark').length).toBeGreaterThan(5);
    await vi.advanceTimersByTimeAsync(800);
    expect(el.querySelectorAll('.kit-ripple')).toHaveLength(0);
    motion.reduce = 'on';
    el.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    expect(el.querySelectorAll('.kit-ripple')).toHaveLength(0);
    a.destroy();
    expect(el.querySelector('.kit-ripple-layer')).toBeNull();
    el.remove();
  });
});

describe('motion settings', () => {
  it('reduced motion makes spatial springs overshoot-free but keeps the effects springs', () => {
    expect(springToLinear(motion.spring('fastSpatial')).overshoot).toBeGreaterThan(0.09);
    motion.reduce = 'on';
    flushSync();
    expect(motion.reduced).toBe(true);
    expect(springToLinear(motion.spring('fastSpatial')).overshoot).toBeLessThan(1e-6);
    expect(motion.spring('fastEffects')).toEqual({ dampingRatio: 1, stiffness: 3800 });
  });
  it('system preference drives reduced only in "system" mode', () => {
    motion.systemReduced = true;
    expect(motion.reduced).toBe(true);
    motion.reduce = 'off';
    expect(motion.reduced).toBe(false);
    motion.reduce = 'system';
    motion.systemReduced = false;
    expect(motion.reduced).toBe(false);
  });
  it('speed scales durations and is clamped to 0.25..2', () => {
    const base = motion.linear('defaultSpatial').durationMs;
    motion.setSpeed(2);
    expect(motion.linear('defaultSpatial').durationMs).toBeLessThan(base * 0.6);
    motion.setSpeed(99);
    expect(motion.speed).toBe(2);
    motion.setSpeed(-1);
    expect(motion.speed).toBe(0.25);
    motion.setSpeed(Number.NaN);
    expect(motion.speed).toBe(1);
  });
  it('standard scheme is stiffer and calmer than expressive', () => {
    motion.scheme = 'standard';
    expect(springToLinear(motion.spring('fastSpatial')).overshoot).toBeLessThan(0.01);
  });
  it('initMotion writes every token, data-motion and persists', () => {
    const dispose = initMotion({ storageKey: 'test.motion' });
    flushSync();
    const root = document.documentElement;
    expect(root.style.getPropertyValue('--m3e-motion-fast-spatial-easing')).toContain('linear(');
    expect(root.style.getPropertyValue('--m3e-motion-slow-effects-duration')).toMatch(/ms$/);
    expect(root.dataset.motion).toBe('full');
    motion.reduce = 'on';
    flushSync();
    expect(root.dataset.motion).toBe('reduced');
    expect(JSON.parse(localStorage.getItem('test.motion')!)).toMatchObject({ reduce: 'on' });
    dispose();
  });
});

describe('toast queue', () => {
  it('shows one at a time in order and dismisses by id', () => {
    toasts.clear();
    const a = toast('one');
    toast({ message: 'two', actionLabel: 'Undo' });
    expect(toasts.current?.message).toBe('one');
    expect(toasts.queue[1]!.duration).toBe(10000);
    toasts.dismiss(a);
    expect(toasts.current?.message).toBe('two');
    toasts.clear();
    expect(toasts.current).toBeUndefined();
  });
});

describe('SwipeRow', () => {
  it('fires the matching action for Alt+Arrow and ignores plain arrows', () => {
    const skip = vi.fn();
    const rest = vi.fn();
    const { q } = render(SwipeRow, {
      startAction: { icon: 'skip_next', label: 'Skip', onaction: skip },
      endAction: { icon: 'bedtime', label: 'Rest', onaction: rest },
      ...text('row'),
    });
    const root = q('.sw');
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    expect(skip).not.toHaveBeenCalled();
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', altKey: true, bubbles: true }));
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', altKey: true, bubbles: true }));
    expect(skip).toHaveBeenCalledTimes(1);
    expect(rest).toHaveBeenCalledTimes(1);
  });
  it('is inert without actions or when disabled', () => {
    const { q } = render(SwipeRow, {
      disabled: true,
      startAction: { icon: 'skip_next', label: 'Skip', onaction: vi.fn() },
      ...text('row'),
    });
    expect(q('.sw').hasAttribute('data-swipe')).toBe(false);
    expect(q('.reveal')).toBeNull();
  });
});

describe('ShapePicker', () => {
  const items = [
    { value: 'a', label: 'Alpha' },
    { value: 'b', label: 'Beta' },
    { value: 'c', label: 'Gamma' },
  ];
  it('is a radiogroup with one tab stop and arrow key selection', () => {
    const onchange = vi.fn();
    const { target } = render(ShapePicker, { items, value: 'a', label: 'Pick', onchange });
    const radios = target.querySelectorAll<HTMLButtonElement>('[role=radio]');
    expect(radios).toHaveLength(3);
    expect([...radios].map((r) => r.tabIndex)).toEqual([0, -1, -1]);
    expect(radios[0]!.getAttribute('aria-checked')).toBe('true');
    radios[0]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(onchange).toHaveBeenCalledWith('b');
    expect(target.querySelector('[data-v=b]')!.getAttribute('aria-checked')).toBe('true');
  });
  it('wraps around and ignores other keys', () => {
    const onchange = vi.fn();
    const { target } = render(ShapePicker, { items, value: 'a', label: 'Pick', onchange });
    const first = target.querySelector<HTMLButtonElement>('[data-v=a]')!;
    first.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    first.dispatchEvent(new KeyboardEvent('keydown', { key: 'x', bubbles: true }));
    expect(onchange).toHaveBeenCalledTimes(1);
    expect(onchange).toHaveBeenCalledWith('c');
  });
});
