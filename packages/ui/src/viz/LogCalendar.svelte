<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import IconButton from '../components/IconButton.svelte';
  import { haptics } from '../haptics';
  import { press } from '../motion/actions';
  import { tooltip } from '../overlay/tooltip';
  import { logCalendarCells, shiftMonth } from './calendar-cells';

  interface Props {
    /** Shown month `YYYY-MM` (bindable). */
    month: string;
    /** ISO dates of logs (repeats count) or a date -> count map. */
    marks: readonly string[] | Readonly<Record<string, number>>;
    /** Expected next date: dashed ring, never an alarm. */
    expected?: string | null;
    /** Today `YYYY-MM-DD`. */
    today: string;
    weekStart?: 0 | 1;
    locale?: string;
    /** Tap a day (past or today): e.g. open the Log sheet on that date. */
    onselect?: (iso: string) => void;
    prevLabel?: string;
    nextLabel?: string;
    /** Per-day accessible label builder. */
    dayLabel?: (iso: string, logged: boolean, expected: boolean) => string;
    class?: string;
  }
  let {
    month = $bindable(),
    marks,
    expected = null,
    today,
    weekStart = 1,
    locale = 'en',
    onselect,
    prevLabel,
    nextLabel,
    dayLabel,
    class: cls = '',
  }: Props = $props();

  const rows = $derived(logCalendarCells(month, marks, expected, today, weekStart));
  const title = $derived(
    /^\d{4}-\d{2}$/.test(month)
      ? new Intl.DateTimeFormat(locale, { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-15T12:00:00Z`))
      : '',
  );
  const heads = $derived(
    Array.from({ length: 7 }, (_, i) =>
      new Intl.DateTimeFormat(locale, { weekday: 'narrow', timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, 1 + ((i + weekStart + 6) % 7)))),
    ),
  );
  const long = (iso: string) => new Intl.DateTimeFormat(locale, { dateStyle: 'full', timeZone: 'UTC' }).format(new Date(`${iso}T12:00:00Z`));
  function go(n: number) {
    month = shiftMonth(month, n);
    haptics.tick();
  }

  // Roving tabindex: the month is one tab stop, arrows move between days (Home/End: week start/end, PageUp/PageDown: month).
  let gridEl: HTMLElement | undefined = $state();
  let focusIso = $state('');
  const enabled = $derived(rows.flat().filter((c) => onselect && !c.future && c.inMonth));
  const stop = $derived(
    enabled.find((c) => c.iso === focusIso)?.iso ?? enabled.find((c) => c.today)?.iso ?? enabled.at(-1)?.iso ?? '',
  );
  function focusDay(iso: string) {
    focusIso = iso;
    queueMicrotask(() => gridEl?.querySelector<HTMLElement>(`[data-iso="${iso}"]`)?.focus());
  }
  function shiftIso(iso: string, days: number): string {
    const d = new Date(`${iso}T12:00:00Z`);
    d.setUTCDate(d.getUTCDate() + days);
    return d.toISOString().slice(0, 10);
  }
  function gridKey(e: KeyboardEvent) {
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-iso]');
    if (!el) return;
    const iso = el.dataset.iso!;
    const rtl = gridEl ? getComputedStyle(gridEl).direction === 'rtl' : false;
    let target = '';
    if (e.key === (rtl ? 'ArrowRight' : 'ArrowLeft')) target = shiftIso(iso, -1);
    else if (e.key === (rtl ? 'ArrowLeft' : 'ArrowRight')) target = shiftIso(iso, 1);
    else if (e.key === 'ArrowUp') target = shiftIso(iso, -7);
    else if (e.key === 'ArrowDown') target = shiftIso(iso, 7);
    else if (e.key === 'Home' || e.key === 'End') {
      const row = rows.find((r) => r.some((c) => c.iso === iso));
      const ok = (row ?? []).filter((c) => enabled.some((x) => x.iso === c.iso));
      target = (e.key === 'Home' ? ok[0] : ok.at(-1))?.iso ?? '';
    } else if (e.key === 'PageUp' || e.key === 'PageDown') {
      e.preventDefault();
      const delta = e.key === 'PageUp' ? -1 : 1;
      month = shiftMonth(month, delta);
      haptics.tick();
      focusIso = '';
      queueMicrotask(() => queueMicrotask(() => focusDay(stop)));
      return;
    } else return;
    e.preventDefault();
    if (!target) return;
    const month2 = target.slice(0, 7);
    if (month2 !== month) {
      if (target > today) return;
      month = month2;
      focusIso = target;
      queueMicrotask(() => queueMicrotask(() => focusDay(target)));
      return;
    }
    if (enabled.some((c) => c.iso === target)) focusDay(target);
  }
</script>

<div class="lc {cls}">
  <div class="hd">
    <IconButton icon="chevron_left" label={prevLabel ?? uiLabels.prevMonth} onclick={() => go(-1)} />
    <h3 class="type-title-medium-emph" aria-live="polite">{title}</h3>
    <IconButton icon="chevron_right" label={nextLabel ?? uiLabels.nextMonth} onclick={() => go(1)} />
  </div>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions (keys are delegated from the focusable day buttons) -->
  <div class="g" role="grid" tabindex="-1" aria-label={title} bind:this={gridEl} onkeydown={gridKey}>
    <div class="row" role="row">
      {#each heads as h, i (i)}<span class="wd" role="columnheader">{h}</span>{/each}
    </div>
    {#each rows as row, r (r)}
      <div class="row" role="row">
        {#each row as c (c.iso)}
          {@const txt = dayLabel ? dayLabel(c.iso, c.logged, c.expected) : `${long(c.iso)}${c.logged ? ', logged' : ''}${c.expected ? ', expected' : ''}`}
          <span role="gridcell" class="cell" class:out={!c.inMonth}>
            {#if onselect && !c.future && c.inMonth}
              <button type="button" class="day hit" data-iso={c.iso} tabindex={c.iso === stop ? 0 : -1} data-logged={c.logged || undefined} data-today={c.today || undefined} data-expected={c.expected || undefined} aria-label={txt} onclick={() => onselect(c.iso)} use:press={{ haptic: false }} use:tooltip={{ text: txt, delay: 400 }}>{c.day}</button>
            {:else}
              <span class="day" data-logged={c.logged || undefined} data-today={c.today || undefined} data-expected={c.expected || undefined} data-future={c.future || undefined} role="img" aria-label={txt}>{c.day}</span>
            {/if}
          </span>
        {/each}
      </div>
    {/each}
  </div>
</div>

<style>
  .lc {
    display: grid;
    gap: 4px;
  }
  .hd {
    display: grid;
    grid-template-columns: 48px 1fr 48px;
    align-items: center;
    text-align: center;
  }
  .hd h3 {
    margin: 0;
    text-transform: capitalize;
  }
  .g {
    display: grid;
    gap: 2px;
  }
  .row {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
  }
  .wd {
    text-align: center;
    padding-block: 4px;
    font-size: 12px;
    line-height: 16px;
    font-weight: 700;
    letter-spacing: 0.4px;
    color: var(--md-sys-color-on-surface-variant);
    text-transform: uppercase;
  }
  .cell {
    display: grid;
    place-items: center;
    min-height: 44px;
  }
  .cell.out {
    visibility: hidden;
  }
  .day {
    position: relative;
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border: 0;
    padding: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--md-sys-color-on-surface);
    font-size: 14px;
    line-height: 20px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration, 200ms) var(--m3e-motion-fast-spatial-easing, ease),
      scale var(--m3e-motion-fast-spatial-duration, 200ms) var(--m3e-motion-fast-spatial-easing, ease),
      background-color var(--m3e-motion-fast-effects-duration, 150ms) ease;
  }
  button.day {
    cursor: pointer;
  }
  button.day:hover {
    background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent);
  }
  button.day:focus-visible {
    outline: 3px solid var(--md-sys-color-primary);
    outline-offset: 2px;
  }
  button.day:active,
  button.day:global([data-pressed]) {
    border-radius: 14px;
    scale: 0.92;
  }
  .day[data-future] {
    color: var(--md-sys-color-on-surface-variant);
  }
  .day[data-today] {
    box-shadow: inset 0 0 0 2px var(--md-sys-color-primary);
    font-weight: 800;
  }
  .day[data-logged] {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
    font-weight: 800;
    border-radius: 16px 16px 16px 6px;
  }
  .day[data-logged][data-today] {
    box-shadow: 0 0 0 3px var(--md-sys-color-surface-container-highest), 0 0 0 5px var(--md-sys-color-primary);
  }
  .day[data-expected] {
    outline: 2.5px dashed var(--md-sys-color-secondary);
    outline-offset: -2px;
    color: var(--md-sys-color-secondary);
    font-weight: 800;
  }
</style>
