<script lang="ts">
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { motion } from '../motion/settings.svelte';

  export interface Bar {
    value: number;
    /** Under the bar (short: a date, an index). */
    label?: string;
    /** `active` = newest / current, `accent` = notable (never an error colour), `muted` = background. */
    tone?: 'default' | 'active' | 'accent' | 'muted';
    /** Small glyph above the value (best run, now). */
    icon?: IconName;
    /** Longer name used by the tooltip and the text alternative (falls back to `label`). */
    name?: string;
  }
  export interface BarChartStrings {
    /** Spoken once when the chart takes focus. */
    hint?: string;
    /** Column headers of the text alternative table. */
    item?: string;
    value?: string;
  }
  interface Props {
    bars: Bar[];
    /** Dashed reference line (e.g. the usual rhythm), same unit as the bar values. */
    line?: number | null;
    /** Legend of the reference line (drawn above the plot, never over the bars). */
    lineLabel?: string;
    /** Plot height in px. */
    height?: number;
    showValues?: boolean;
    /** Accessible summary of the whole chart. */
    label: string;
    /** Appended to the spoken values. */
    unit?: string;
    /** Tooltip text of one bar. Default: `name or label: value unit`. */
    describe?: (bar: Bar, index: number) => string;
    strings?: BarChartStrings;
    /** `false` for charts inside a button: no focus, no tooltip, hidden from assistive tech (the button speaks). */
    interactive?: boolean;
    class?: string;
  }
  let {
    bars,
    line = null,
    lineLabel,
    height = 140,
    showValues,
    label,
    unit = '',
    describe,
    strings = {},
    interactive = true,
    class: cls = '',
  }: Props = $props();

  const TOP = 22;
  const max = $derived(Math.max(1, line ?? 0, ...bars.map((b) => b.value)));
  const frac = (v: number) => Math.max(0.03, v / max);
  const area = $derived(height - 20 - TOP);

  // Responsive: values and labels only when they fit, the tooltip always has them.
  let width = $state(0);
  const colW = $derived(width > 0 ? (width - (bars.length - 1) * (bars.length > 10 ? 4 : 8)) / Math.max(1, bars.length) : 40);
  const digits = $derived(Math.max(1, ...bars.map((b) => String(b.value).length)));
  const values = $derived(showValues ?? (bars.length <= 14 && colW >= digits * 7.5 + 6));
  const labelEvery = $derived(Math.max(1, Math.ceil(46 / Math.max(8, colW))));

  const text = (b: Bar, i: number) =>
    describe ? describe(b, i) : `${b.name ?? b.label ?? `#${i + 1}`}: ${b.value}${unit ? ` ${unit}` : ''}`;

  // Pointer and keyboard share one "active" column.
  let active = $state<number | null>(null);
  let plot: HTMLElement | undefined = $state();
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  const at = (e: PointerEvent) => {
    if (!plot) return null;
    const r = plot.getBoundingClientRect();
    return Math.min(bars.length - 1, Math.max(0, Math.floor(((e.clientX - r.left) / Math.max(1, r.width)) * bars.length)));
  };
  function move(e: PointerEvent) {
    clearTimeout(hideTimer);
    active = at(e);
  }
  function leave(e: PointerEvent) {
    if (e.pointerType === 'touch') {
      hideTimer = setTimeout(() => (active = null), 2200);
      return;
    }
    if (document.activeElement !== plot) active = null;
  }
  function key(e: KeyboardEvent) {
    const n = bars.length;
    if (!n) return;
    if (e.key === 'Escape' && active != null) {
      active = null;
      e.stopPropagation();
      return;
    }
    const cur = active ?? n;
    const rtl = document.dir === 'rtl';
    const next =
      e.key === 'ArrowRight' ? cur + (rtl ? -1 : 1)
      : e.key === 'ArrowLeft' ? cur + (rtl ? 1 : -1)
      : e.key === 'Home' ? 0
      : e.key === 'End' ? n - 1
      : null;
    if (next == null) return;
    e.preventDefault();
    active = Math.min(n - 1, Math.max(0, next));
  }
  const header = $derived(strings.item ?? 'Item');
  const valueHeader = $derived(strings.value ?? (unit || 'Value'));
</script>

<div class="bc {cls}" style:--bc-h="{height}px" style:--bc-top="{TOP}px" data-anim={!motion.reduced || undefined} data-dense={bars.length > 10 || undefined} bind:clientWidth={width}>
  {#if interactive}
    {#if line != null && line > 0 && lineLabel}
      <p class="lg" aria-hidden="true"><span class="dash"></span>{lineLabel}</p>
    {/if}
    <table class="sr-only">
      <caption>{label}{line != null && line > 0 && lineLabel ? `. ${lineLabel}` : ''}</caption>
      <thead><tr><th scope="col">{header}</th><th scope="col">{valueHeader}</th></tr></thead>
      <tbody>
        {#each bars as b, i (i)}
          <tr><th scope="row">{b.name ?? b.label ?? `#${i + 1}`}</th><td>{b.value}{unit ? ` ${unit}` : ''}</td></tr>
        {/each}
      </tbody>
    </table>
    <div class="sr-only" aria-live="polite">{active != null && bars[active] ? text(bars[active]!, active) : ''}</div>
  {/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a chart is scrubbed with pointer and arrow keys) -->
  <div
    bind:this={plot}
    class="plot"
    style:--n={bars.length}
    role={interactive ? 'group' : undefined}
    aria-label={interactive ? `${label}. ${strings.hint ?? 'Use the arrow keys to read each value.'}` : undefined}
    aria-hidden={interactive ? undefined : 'true'}
    tabindex={interactive ? 0 : undefined}
    onpointermove={interactive ? move : undefined}
    onpointerdown={interactive ? move : undefined}
    onpointerleave={interactive ? leave : undefined}
    onkeydown={interactive ? key : undefined}
    onfocus={interactive ? () => (active ??= bars.length - 1) : undefined}
    onblur={interactive ? () => (active = null) : undefined}
  >
    {#if line != null && line > 0}
      <div class="ln" style:bottom="{20 + (line / max) * area}px" aria-hidden="true"></div>
    {/if}
    {#each bars as b, i (i)}
      <div class="col" data-tone={b.tone ?? 'default'} data-active={active === i || undefined} style:--f={frac(b.value)} style:--i={i} aria-hidden="true">
        <div class="track">
          <span class="bar"></span>
          {#if values || b.icon}
            <span class="v" style:bottom="calc(var(--f) * {area}px + 4px)">
              {#if b.icon}<Icon name={b.icon} size={16} fill />{/if}
              {#if values}<b>{b.value}</b>{/if}
            </span>
          {/if}
        </div>
        <span class="lb">{i % labelEvery === 0 || i === bars.length - 1 ? (b.label ?? '') : ''}</span>
      </div>
    {/each}
    {#if interactive && active != null && bars[active]}
      {@const f = frac(bars[active]!.value)}
      <span
        class="tip"
        aria-hidden="true"
        data-edge={active < 1.5 ? 'start' : active > bars.length - 2.5 ? 'end' : undefined}
        style:left="{((active + 0.5) / bars.length) * 100}%"
        style:bottom="calc({f} * {area}px + 20px + 28px)"
      >{text(bars[active]!, active)}</span>
    {/if}
  </div>
</div>

<style>
  .bc {
    position: relative;
    width: 100%;
  }
  .lg {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    margin: 0 0 6px;
    font-size: 12px;
    line-height: 16px;
    font-weight: 700;
    letter-spacing: 0.2px;
    color: var(--md-sys-color-on-surface-variant);
  }
  .dash {
    width: 18px;
    border-top: 2px dashed var(--bc-line, var(--md-sys-color-outline));
  }
  .plot {
    position: relative;
    display: grid;
    grid-template-columns: repeat(var(--n), minmax(0, 1fr));
    gap: 8px;
    height: var(--bc-h);
    border-radius: 12px;
    outline: none;
  }
  .plot:focus-visible {
    outline: 3px solid var(--md-sys-color-primary);
    outline-offset: 4px;
  }
  [data-dense] .plot {
    gap: 4px;
  }
  .col {
    --bar: var(--bc-bar, var(--md-sys-color-primary-container));
    --on: var(--bc-ink, var(--md-sys-color-on-primary-container));
    display: grid;
    grid-template-rows: 1fr 20px;
    min-width: 0;
  }
  .col[data-tone='active'] {
    --bar: var(--bc-active, var(--md-sys-color-primary));
    --on: var(--bc-active, var(--md-sys-color-primary));
  }
  .col[data-tone='accent'] {
    --bar: var(--bc-accent, var(--md-sys-color-secondary-container));
    --on: var(--bc-accent-ink, var(--md-sys-color-on-secondary-container));
  }
  .col[data-tone='muted'] {
    --bar: var(--md-sys-color-surface-container-highest);
    --on: var(--md-sys-color-on-surface-variant);
  }
  .track {
    position: relative;
    height: calc(var(--bc-h) - 20px);
  }
  .bar {
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    height: calc(var(--f) * (var(--bc-h) - 20px - var(--bc-top)));
    border-radius: 12px 12px 5px 5px;
    background: var(--bar);
    transform-origin: bottom;
    transition: scale var(--m3e-motion-fast-spatial-duration, 300ms) var(--m3e-motion-fast-spatial-easing, ease);
  }
  .col[data-active] .bar {
    scale: 1.08 1;
    box-shadow: 0 0 0 2.5px var(--md-sys-color-primary);
  }
  [data-dense] .bar {
    border-radius: 8px 8px 3px 3px;
  }
  [data-anim] .bar {
    animation: rise var(--m3e-motion-default-spatial-duration, 400ms) var(--m3e-motion-default-spatial-easing, ease) both;
    animation-delay: calc(min(var(--i), 12) * 35ms);
  }
  @keyframes rise {
    from {
      clip-path: inset(100% 0 0 0);
      translate: 0 8px;
    }
    to {
      clip-path: inset(0 0 0 0);
      translate: 0 0;
    }
  }
  .v {
    position: absolute;
    inset-inline: 0;
    z-index: 3;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0;
    color: var(--on);
    font-size: 12px;
    line-height: 14px;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  /* The dashed line passes behind the numbers: each value sits on a small halo. */
  .v b {
    padding-inline: 3px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--bc-halo, var(--md-sys-color-surface-container)) 88%, transparent);
    font-weight: 800;
    color: var(--bc-value, var(--md-sys-color-on-surface));
  }
  .lb {
    align-self: end;
    text-align: center;
    font-size: 12px;
    line-height: 16px;
    letter-spacing: 0.2px;
    color: var(--md-sys-color-on-surface-variant);
    overflow: visible;
    white-space: nowrap;
  }
  .ln {
    position: absolute;
    inset-inline: 0;
    border-top: 2px dashed var(--bc-line, var(--md-sys-color-outline));
    z-index: 1;
    pointer-events: none;
  }
  .tip {
    position: absolute;
    z-index: 5;
    translate: -50% 0;
    max-inline-size: 70%;
    padding: 4px 10px;
    border-radius: 10px;
    background: var(--md-sys-color-inverse-surface);
    color: var(--md-sys-color-inverse-on-surface);
    font-size: 12px;
    line-height: 16px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    pointer-events: none;
    animation: tip-in var(--m3e-motion-fast-effects-duration, 150ms) var(--m3e-motion-fast-effects-easing, ease) both;
  }
  .tip[data-edge='start'] {
    translate: -20% 0;
  }
  .tip[data-edge='end'] {
    translate: -80% 0;
  }
  @keyframes tip-in {
    from {
      opacity: 0;
    }
  }
</style>
