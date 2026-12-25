<script lang="ts">
  import { haptics } from '../haptics';
  import { clamp } from '../util';

  interface Props {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    size?: 'xs' | 's' | 'm' | 'l' | 'xl';
    label: string;
    disabled?: boolean;
    /** Show the value bubble while dragging / focused. */
    showValue?: boolean;
    /** Tick dots for every step (use with a small number of steps). */
    ticks?: boolean;
    format?: (v: number) => string;
    onchange?: (v: number) => void;
    class?: string;
    force?: string;
  }
  let {
    value = $bindable(0),
    min = 0,
    max = 100,
    step = 1,
    size = 'm',
    label,
    disabled = false,
    showValue = true,
    ticks = false,
    format = (v: number) => String(v),
    onchange,
    class: cls = '',
    force,
  }: Props = $props();

  let el: HTMLDivElement | undefined = $state();
  let dragging = $state(false);
  const p = $derived((clamp(value, min, max) - min) / (max - min || 1));
  const decimals = $derived((String(step).split('.')[1] ?? '').length);
  const snap = (v: number) => Number((Math.round((v - min) / step) * step + min).toFixed(decimals));

  function setFromX(clientX: number) {
    if (!el) return;
    const r = el.getBoundingClientRect();
    const rtl = getComputedStyle(el).direction === 'rtl';
    let t = (clientX - r.left) / r.width;
    if (rtl) t = 1 - t;
    const next = clamp(snap(min + clamp(t, 0, 1) * (max - min)), min, max);
    if (next !== value) {
      value = next;
      haptics.tick();
      onchange?.(next);
    }
  }
  function down(e: PointerEvent) {
    if (disabled) return;
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setFromX(e.clientX);
  }
  function move(e: PointerEvent) {
    if (dragging) setFromX(e.clientX);
  }
  function up() {
    dragging = false;
  }
  function key(e: KeyboardEvent) {
    if (disabled) return;
    const big = Math.max(step, (max - min) / 10);
    const rtl = el ? getComputedStyle(el).direction === 'rtl' : false;
    const map: Record<string, number> = {
      ArrowRight: rtl ? -step : step,
      ArrowUp: step,
      ArrowLeft: rtl ? step : -step,
      ArrowDown: -step,
      PageUp: big,
      PageDown: -big,
    };
    let next: number | undefined;
    if (e.key in map) next = value + map[e.key]!;
    else if (e.key === 'Home') next = min;
    else if (e.key === 'End') next = max;
    if (next === undefined) return;
    e.preventDefault();
    next = clamp(snap(next), min, max);
    if (next !== value) {
      value = next;
      haptics.tick();
      onchange?.(next);
    }
  }
  const tickList = $derived(ticks ? Array.from({ length: Math.floor((max - min) / step) + 1 }, (_, i) => i / Math.max(1, Math.floor((max - min) / step))) : []);
</script>

<div
  bind:this={el}
  class="sl-root {cls}"
  data-size={size}
  data-dragging={dragging}
  data-force={force}
  role="slider"
  tabindex={disabled ? -1 : 0}
  aria-label={label}
  aria-valuemin={min}
  aria-valuemax={max}
  aria-valuenow={value}
  aria-valuetext={format(value)}
  aria-disabled={disabled || undefined}
  style:--p={p}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onkeydown={key}
>
  <div class="active"></div>
  <div class="inactive"></div>
  <div class="handle"></div>
  {#each tickList as t}
    <i class="tick" class:on={t <= p} style:--t={t}></i>
  {/each}
  {#if showValue}<output class="bubble" aria-hidden="true">{format(value)}</output>{/if}
</div>

<style>
  .sl-root {
    --th: 40px;
    --hw: 4px;
    --gap: 6px;
    position: relative;
    width: 100%;
    min-width: 96px;
    height: max(var(--th), 48px);
    touch-action: pan-y;
    cursor: pointer;
    user-select: none;
    -webkit-user-select: none;
    outline-offset: 4px;
  }
  .sl-root[data-size='xs'] { --th: 16px; }
  .sl-root[data-size='s'] { --th: 24px; }
  .sl-root[data-size='l'] { --th: 56px; }
  .sl-root[data-size='xl'] { --th: 96px; }
  .active,
  .inactive {
    position: absolute;
    top: 50%;
    height: var(--th);
    margin-top: calc(var(--th) / -2);
    transition: border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .active {
    inset-inline-start: 0;
    width: max(0px, calc(var(--p) * (100% - var(--hw)) - var(--gap)));
    background: var(--md-sys-color-primary);
    border-radius: calc(var(--th) / 2) 4px 4px calc(var(--th) / 2);
  }
  .inactive {
    inset-inline-end: 0;
    width: max(0px, calc((1 - var(--p)) * (100% - var(--hw)) - var(--gap)));
    background: var(--md-sys-color-secondary-container);
    border-radius: 4px calc(var(--th) / 2) calc(var(--th) / 2) 4px;
  }
  :global([dir='rtl']) .active { border-radius: 4px calc(var(--th) / 2) calc(var(--th) / 2) 4px; }
  :global([dir='rtl']) .inactive { border-radius: calc(var(--th) / 2) 4px 4px calc(var(--th) / 2); }
  .handle {
    position: absolute;
    top: 50%;
    inset-inline-start: calc(var(--p) * (100% - var(--hw)));
    width: var(--hw);
    height: calc(var(--th) + 16px);
    margin-top: calc((var(--th) + 16px) / -2);
    border-radius: 2px;
    background: var(--md-sys-color-primary);
    transition: width var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .sl-root[data-dragging='true'] { --hw: 2px; }
  .tick {
    position: absolute;
    top: 50%;
    inset-inline-start: calc(var(--t) * (100% - 8px) + 2px);
    width: 4px;
    height: 4px;
    margin-top: -2px;
    border-radius: 50%;
    background: var(--md-sys-color-on-secondary-container);
    opacity: 0.7;
  }
  .tick.on {
    background: var(--md-sys-color-on-primary);
  }
  .bubble {
    position: absolute;
    bottom: calc(100% - 4px);
    inset-inline-start: calc(var(--p) * (100% - var(--hw)) + var(--hw) / 2);
    translate: -50% 4px;
    scale: 0.6;
    opacity: 0;
    min-width: 44px;
    padding: 10px 12px;
    border-radius: 22px;
    background: var(--md-sys-color-inverse-surface);
    color: var(--md-sys-color-inverse-on-surface);
    font-size: 14px;
    line-height: 20px;
    font-weight: 600;
    text-align: center;
    pointer-events: none;
    transition:
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .sl-root[data-dragging='true'] .bubble,
  .sl-root:focus-visible .bubble,
  .sl-root[data-force~='focus'] .bubble {
    scale: 1;
    opacity: 1;
  }
  .sl-root[aria-disabled='true'] {
    opacity: 0.38;
    cursor: default;
  }
</style>
