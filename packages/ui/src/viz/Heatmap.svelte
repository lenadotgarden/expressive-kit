<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { parseIso, today as todayCivil } from '../calendar';
  import { computePosition } from '../overlay/floating';
  import { heatLevel, heatmapGrid } from './logic';

  interface Props {
    /** ISO date -> value (counts or 0..1 intensity). Missing = 0. */
    data: Record<string, number>;
    /** Last day shown (ISO). Default today. */
    end?: string;
    weeks?: number;
    weekStart?: 0 | 1;
    /** Value that maps to the strongest step. Default: the max in data. */
    max?: number;
    levels?: number;
    color?: string;
    locale?: string;
    label?: string;
    /** Legend end labels (the app passes translated ones). */
    lessLabel?: string;
    moreLabel?: string;
    /** Text for the tooltip: (date label, value) -> string. */
    describe?: (dateLabel: string, value: number) => string;
    onselect?: (iso: string, value: number) => void;
    class?: string;
  }
  let {
    data,
    end,
    weeks = 53,
    weekStart = 1,
    max,
    levels = 4,
    color,
    locale = 'en',
    label = 'Activity',
    lessLabel,
    moreLabel,
    describe = (d, v) => `${d}: ${v}`,
    onselect,
    class: cls = '',
  }: Props = $props();

  const now = todayCivil();
  const endC = $derived((end ? parseIso(end) : null) ?? now);
  const cells = $derived(heatmapGrid(endC, weeks, weekStart, now));
  const top = $derived(max ?? Math.max(1, ...Object.values(data)));
  let tip = $state<{ text: string; x: number; y: number } | null>(null);
  let scroller: HTMLElement | undefined = $state();
  let grid: HTMLElement | undefined = $state();
  let focusIso = $state('');

  const fmt = $derived(new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' }));
  const dateLabel = (iso: string) => {
    const c = parseIso(iso)!;
    return fmt.format(new Date(Date.UTC(c.y, c.m - 1, c.d)));
  };
  const months = $derived.by(() => {
    const out: Array<{ col: number; name: string }> = [];
    let last = -1;
    for (let col = 0; col < weeks; col++) {
      const c = parseIso(cells[col * 7]!.iso)!;
      if (c.m !== last && (col === 0 || c.d <= 7)) {
        out.push({ col, name: new Intl.DateTimeFormat(locale, { month: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(c.y, c.m - 1, 1))) });
        last = c.m;
      }
    }
    // drop a label that would collide with the next one
    return out.filter((m, i) => !out[i + 1] || out[i + 1]!.col - m.col >= 3);
  });
  const dayLabels = $derived(
    [0, 1, 2, 3, 4, 5, 6].map((r) => new Intl.DateTimeFormat(locale, { weekday: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2023, 0, 1 + ((weekStart + r) % 7))))),
  );
  const rowsOf = [0, 1, 2, 3, 4, 5, 6];
  const total = $derived(Object.entries(data).reduce((s, [k, v]) => (cells.some((c) => c.iso === k) ? s + v : s), 0));

  $effect(() => {
    void cells;
    if (scroller) scroller.scrollLeft = scroller.scrollWidth;
  });
  $effect(() => {
    focusIso ||= cells.filter((c) => !c.future).at(-1)?.iso ?? '';
  });

  function show(iso: string, el: HTMLElement) {
    const v = data[iso] ?? 0;
    const r = el.getBoundingClientRect();
    const text = describe(dateLabel(iso), v);
    // measure with a rough width: the tooltip box is positioned after render via computePosition
    const w = Math.min(220, text.length * 7 + 20);
    const p = computePosition(r, { width: w, height: 28 }, 'top', { width: innerWidth, height: innerHeight }, { offset: 6 });
    tip = { text, x: p.x, y: p.y };
  }
  function over(e: Event) {
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-iso]');
    if (el) show(el.dataset.iso!, el);
  }
  function key(e: KeyboardEvent) {
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-iso]');
    if (!el) return;
    const col = Number(el.dataset.col);
    const row = Number(el.dataset.row);
    const rtl = getComputedStyle(grid!).direction === 'rtl';
    let nc = col;
    let nr = row;
    if (e.key === 'ArrowUp') nr--;
    else if (e.key === 'ArrowDown') nr++;
    else if (e.key === (rtl ? 'ArrowRight' : 'ArrowLeft')) nc--;
    else if (e.key === (rtl ? 'ArrowLeft' : 'ArrowRight')) nc++;
    else if (e.key === 'Home') nc = 0;
    else if (e.key === 'End') nc = weeks - 1;
    else if (e.key === 'PageUp') nc -= 4;
    else if (e.key === 'PageDown') nc += 4;
    else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      onselect?.(el.dataset.iso!, data[el.dataset.iso!] ?? 0);
      return;
    } else return;
    e.preventDefault();
    nc = Math.max(0, Math.min(weeks - 1, nc));
    nr = Math.max(0, Math.min(6, nr));
    // a step into the unfilled part of the last week lands on the last real day
    const next = cells.find((c) => c.col === nc && c.row === nr && !c.future) ?? (nc === weeks - 1 ? cells.filter((c) => !c.future).at(-1) : undefined);
    if (next) {
      focusIso = next.iso;
      queueMicrotask(() => grid?.querySelector<HTMLElement>(`[data-iso="${next.iso}"]`)?.focus());
    }
  }
</script>

<!-- 371 cells of 13 px are a data grid, not 371 separate targets: exempt from the 48 px rule, reachable by arrow keys and by scrubbing -->
<div class="hm {cls}" style:--hm-color={color} style:--weeks={weeks} data-touch-exempt="dense-grid">
  <div class="scroll" bind:this={scroller}>
    <div class="inner" style:--weeks={weeks}>
      <div class="months" aria-hidden="true">
        {#each months as m}<span style:grid-column="{m.col + 1} / span 3">{m.name}</span>{/each}
      </div>
      <div class="days" aria-hidden="true">
        {#each dayLabels as d, i}{#if i % 2 === 0}<span style:grid-row={i + 1}>{d}</span>{/if}{/each}
      </div>
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions (events are delegated from the focusable day buttons) -->
      <div
        class="grid"
        bind:this={grid}
        role="grid"
        tabindex="-1"
        aria-label="{label}: {total}"
        aria-rowcount={7}
        aria-colcount={weeks}
        onpointerover={over}
        onpointerleave={() => (tip = null)}
        onfocusin={over}
        onfocusout={() => (tip = null)}
        onkeydown={key}
      >
        {#each rowsOf as r (r)}
          <div class="gr" role="row" aria-rowindex={r + 1}>
            {#each cells.filter((c) => c.row === r) as c (c.iso)}
              {#if c.future}
                <span class="cell future" style:grid-column={c.col + 1} style:grid-row={c.row + 1} aria-hidden="true"></span>
              {:else}
                {@const v = data[c.iso] ?? 0}
                <span class="gc" role="gridcell" aria-colindex={c.col + 1} style:grid-column={c.col + 1} style:grid-row={c.row + 1}>
                  <button
                    type="button"
                    class="cell"
                    data-l={heatLevel(v, top, levels)}
                    data-iso={c.iso}
                    data-col={c.col}
                    data-row={c.row}
                    tabindex={c.iso === focusIso ? 0 : -1}
                    aria-label={describe(dateLabel(c.iso), v)}
                    onclick={() => onselect?.(c.iso, v)}
                  ></button>
                </span>
              {/if}
            {/each}
          </div>
        {/each}
      </div>
    </div>
  </div>
  <div class="legend" aria-hidden="true">
    <span>{lessLabel ?? uiLabels.less}</span>
    {#each Array.from({ length: levels + 1 }) as _, i}<i class="cell" data-l={i}></i>{/each}
    <span>{moreLabel ?? uiLabels.more}</span>
  </div>
  {#if tip}<div class="tip" role="tooltip" style:left="{tip.x}px" style:top="{tip.y}px">{tip.text}</div>{/if}
</div>

<style>
  .hm {
    --hm-color: var(--md-sys-color-primary);
    --gap: 3px;
    /* cells grow with the card (13 px floor: it scrolls sideways on a phone, 20 px cap) */
    --cell-min: 13px;
    --cell: clamp(var(--cell-min), calc((100cqw - 46px - var(--weeks, 53) * var(--gap)) / var(--weeks, 53)), 20px);
    display: grid;
    gap: 8px;
    min-width: 0;
    container-type: inline-size;
  }
  .gr,
  .gc {
    display: contents;
  }
  /* a mouse can hit a smaller cell: the whole year then fits the card without a sideways scrollbar */
  @media (pointer: fine) {
    .hm {
      --cell-min: 10px;
    }
  }
  .scroll {
    overflow-x: auto;
    overflow-y: hidden;
    overscroll-behavior: contain;
    padding: 4px 2px 8px;
    scrollbar-width: thin;
  }
  .inner {
    display: grid;
    grid-template-columns: 32px auto;
    grid-template-rows: 16px auto;
    column-gap: 6px;
    row-gap: 4px;
    width: max-content;
  }
  .months {
    grid-column: 2;
    display: grid;
    grid-template-columns: repeat(var(--weeks), var(--cell));
    column-gap: var(--gap);
    font-size: 12px;
    line-height: 16px;
    color: var(--md-sys-color-on-surface-variant);
    font-weight: 600;
    white-space: nowrap;
  }
  .days {
    position: sticky;
    inset-inline-start: 0;
    z-index: 2;
    background: var(--md-sys-color-surface-container-highest);
    grid-column: 1;
    grid-row: 2;
    display: grid;
    grid-template-rows: repeat(7, var(--cell));
    row-gap: var(--gap);
    font-size: 12px;
    line-height: var(--cell);
    color: var(--md-sys-color-on-surface-variant);
    font-weight: 600;
  }
  .grid {
    grid-column: 2;
    grid-row: 2;
    display: grid;
    grid-template-columns: repeat(var(--weeks), var(--cell));
    grid-template-rows: repeat(7, var(--cell));
    gap: var(--gap);
  }
  .cell {
    display: block;
    width: var(--cell);
    height: var(--cell);
    border-radius: 4px;
    padding: 0;
    background: color-mix(in oklab, var(--hm-color) calc(var(--l, 0) * 22% + 0%), var(--md-sys-color-surface-container-highest));
    transition: border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing), scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .cell[data-l='0'] { --l: 0; }
  .cell[data-l='1'] { --l: 1.3; }
  .cell[data-l='2'] { --l: 2.6; }
  .cell[data-l='3'] { --l: 3.9; }
  .cell[data-l='4'] { --l: 4.55; }
  .cell[data-l='5'] { --l: 4.55; }
  .cell.future {
    background: transparent;
  }
  button.cell:hover,
  button.cell:focus-visible {
    border-radius: 6px;
    scale: 1.25;
    position: relative;
    z-index: 1;
    outline-offset: 1px;
  }
  .legend {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 3px;
    font-size: 12px;
    color: var(--md-sys-color-on-surface-variant);
    font-weight: 600;
  }
  .legend span:first-child {
    margin-inline-end: 4px;
  }
  .legend span:last-child {
    margin-inline-start: 4px;
  }
  .tip {
    position: fixed;
    z-index: 2000;
    padding: 4px 8px;
    border-radius: 8px;
    background: var(--md-sys-color-inverse-surface);
    color: var(--md-sys-color-inverse-on-surface);
    font-size: 12px;
    line-height: 16px;
    font-weight: 500;
    pointer-events: none;
    white-space: nowrap;
  }
</style>
