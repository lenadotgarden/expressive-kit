<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { type Civil, addDays, addMonths, compare, monthGrid, parseIso, startOfWeek, toIso, today as todayCivil, weekday } from '../calendar';
  import { haptics } from '../haptics';
  import { motion } from '../motion/settings.svelte';
  import { animateSpring } from '../motion/waapi';
  import IconButton from './IconButton.svelte';

  interface Props {
    /** ISO date YYYY-MM-DD. */
    value?: string;
    min?: string;
    max?: string;
    /** 0 = Sunday, 1 = Monday. */
    weekStart?: 0 | 1;
    locale?: string;
    label?: string;
    onchange?: (iso: string) => void;
    class?: string;
  }
  let { value = $bindable(''), min, max, weekStart = 1, locale = 'en', label, onchange, class: cls = '' }: Props = $props();

  const now = todayCivil();
  const sel = $derived(parseIso(value));
  let view = $state<{ y: number; m: number }>({ y: (parseIso(value) ?? now).y, m: (parseIso(value) ?? now).m });
  let focus = $state<Civil>(parseIso(value) ?? now);
  let gridEl: HTMLElement | undefined = $state();
  let dir = 1;

  const rows = $derived(monthGrid(view.y, view.m, weekStart));
  const minC = $derived(min ? parseIso(min) : null);
  const maxC = $derived(max ? parseIso(max) : null);
  const monthLabel = $derived(new Intl.DateTimeFormat(locale, { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(Date.UTC(view.y, view.m - 1, 1))));
  const dayNames = $derived(
    Array.from({ length: 7 }, (_, i) => {
      const d = (weekStart + i) % 7;
      const ref = new Date(Date.UTC(2023, 0, 1 + d)); // 2023-01-01 is a Sunday
      return {
        short: new Intl.DateTimeFormat(locale, { weekday: 'narrow', timeZone: 'UTC' }).format(ref),
        long: new Intl.DateTimeFormat(locale, { weekday: 'long', timeZone: 'UTC' }).format(ref),
      };
    }),
  );
  const disabled = (c: Civil) => (minC ? compare(c, minC) < 0 : false) || (maxC ? compare(c, maxC) > 0 : false);
  const fmtLong = (c: Civil) => new Intl.DateTimeFormat(locale, { dateStyle: 'full', timeZone: 'UTC' }).format(new Date(Date.UTC(c.y, c.m - 1, c.d)));

  function showMonth(y: number, m: number, direction: number) {
    dir = direction;
    view = { y, m };
    queueMicrotask(() => gridEl && animateSpring(gridEl, [{ translate: `${24 * dir}px 0`, opacity: 0 }, { translate: '0 0', opacity: 1 }], 'defaultSpatial', { flourish: true }));
  }
  function step(n: number) {
    const c = addMonths({ y: view.y, m: view.m, d: 1 }, n);
    showMonth(c.y, c.m, n);
    focus = { y: c.y, m: c.m, d: Math.min(focus.d, 28) };
  }
  function pick(c: Civil) {
    if (disabled(c)) return;
    value = toIso(c);
    focus = c;
    haptics.tick();
    onchange?.(value);
    if (c.m !== view.m || c.y !== view.y) showMonth(c.y, c.m, compare(c, { y: view.y, m: view.m, d: 1 }) > 0 ? 1 : -1);
  }
  function moveFocus(c: Civil) {
    focus = c;
    if (c.m !== view.m || c.y !== view.y) showMonth(c.y, c.m, compare(c, { y: view.y, m: view.m, d: 1 }) > 0 ? 1 : -1);
    queueMicrotask(() => gridEl?.querySelector<HTMLElement>(`[data-iso="${toIso(c)}"]`)?.focus());
  }
  function key(e: KeyboardEvent) {
    const rtl = gridEl ? getComputedStyle(gridEl).direction === 'rtl' : false;
    const map: Record<string, () => Civil> = {
      ArrowLeft: () => addDays(focus, rtl ? 1 : -1),
      ArrowRight: () => addDays(focus, rtl ? -1 : 1),
      ArrowUp: () => addDays(focus, -7),
      ArrowDown: () => addDays(focus, 7),
      PageUp: () => addMonths(focus, e.shiftKey ? -12 : -1),
      PageDown: () => addMonths(focus, e.shiftKey ? 12 : 1),
      Home: () => startOfWeek(focus, weekStart),
      End: () => addDays(startOfWeek(focus, weekStart), 6),
    };
    const f = map[e.key];
    if (f) {
      e.preventDefault();
      moveFocus(f());
    }
  }
  void weekday;
  void motion;
</script>

<div class="dp {cls}" role="group" aria-label={label ?? uiLabels.chooseDate}>
  <div class="head">
    <IconButton icon="chevron_left" label={uiLabels.prevMonth} size="s" onclick={() => step(-1)} />
    <h3 class="title" aria-live="polite">{monthLabel}</h3>
    <IconButton icon="chevron_right" label={uiLabels.nextMonth} size="s" onclick={() => step(1)} />
  </div>
  <table class="grid" role="grid" aria-label={monthLabel} bind:this={gridEl} onkeydown={key}>
    <thead>
      <tr>
        {#each dayNames as d}<th scope="col" abbr={d.long}>{d.short}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each rows as r}
        <tr>
          {#each r as c (toIso(c))}
            {@const inMonth = c.m === view.m}
            {@const on = sel ? compare(sel, c) === 0 : false}
            {@const isToday = compare(c, now) === 0}
            <td role="gridcell" aria-selected={on}>
              <button
                type="button"
                class="day hit"
                class:out={!inMonth}
                class:on
                class:today={isToday}
                data-iso={toIso(c)}
                tabindex={compare(c, focus) === 0 ? 0 : -1}
                disabled={disabled(c)}
                aria-label={fmtLong(c)}
                aria-current={isToday ? 'date' : undefined}
                onclick={() => pick(c)}
              >
                <span>{c.d}</span>
              </button>
            </td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .dp {
    width: min(100%, 336px);
    padding: 8px 12px 12px;
    border-radius: 28px;
    background: var(--md-sys-color-surface-container-high);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-block: 4px;
  }
  .title {
    margin: 0;
    font-size: 14px;
    line-height: 20px;
    font-weight: 700;
    letter-spacing: 0.1px;
    text-transform: capitalize;
  }
  .grid {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
  }
  th {
    height: 40px;
    font-size: 12px;
    font-weight: 600;
    color: var(--md-sys-color-on-surface-variant);
    letter-spacing: 0.5px;
  }
  td {
    padding: 0;
    text-align: center;
  }
  .day {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    margin: 0 auto;
    border-radius: 50%;
    font-size: 14px;
    font-weight: 500;
    color: var(--md-sys-color-on-surface);
    font-variant-numeric: tabular-nums;
    transition:
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .day.out {
    color: var(--md-sys-color-on-surface-variant);
    font-weight: 400;
  }
  @media (hover: hover) {
    .day:hover:not(:disabled, .on) {
      background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent);
    }
  }
  .day:active:not(:disabled) {
    scale: 0.9;
  }
  .day.today:not(.on) {
    box-shadow: inset 0 0 0 1px var(--md-sys-color-primary);
    color: var(--md-sys-color-primary);
    font-weight: 700;
  }
  .day.on {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
    border-radius: 14px;
    font-weight: 700;
  }
  .day:disabled {
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
    cursor: default;
  }
</style>
