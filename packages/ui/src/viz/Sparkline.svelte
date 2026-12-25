<script lang="ts">
  import { motion } from '../motion/settings.svelte';
  import { sparkPath } from './logic';

  interface Props {
    values: number[];
    width?: number;
    height?: number;
    stroke?: number;
    color?: string;
    /** Fill the available width (re-measured on resize) instead of the fixed `width`. */
    fit?: boolean;
    /** Soft area under the line. */
    area?: boolean;
    label?: string;
    class?: string;
  }
  let { values, width: baseWidth = 120, height = 36, stroke = 2.5, color, area = true, fit = false, label, class: cls = '' }: Props = $props();
  let measured = $state(0);
  const width = $derived(fit && measured > 0 ? Math.round(measured) : baseWidth);
  const id = $props.id();
  const path = $derived(sparkPath(values, width, height, stroke + 1));
  const last = $derived(path.points[path.points.length - 1]);
  const summary = $derived(label ?? (values.length ? `Trend, ${values.length} points, from ${values[0]} to ${values[values.length - 1]}` : 'No data'));
</script>

{#if fit}<div class="fitbox" bind:clientWidth={measured}></div>{/if}
<svg class="sp {cls}" class:fit {width} {height} viewBox="0 0 {width} {height}" role="img" aria-label={summary} style:--sp-color={color} data-anim={!motion.reduced || undefined}>
  <defs>
    <linearGradient id="g-{id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="var(--sp-color, var(--md-sys-color-primary))" stop-opacity="0.32" />
      <stop offset="1" stop-color="var(--sp-color, var(--md-sys-color-primary))" stop-opacity="0" />
    </linearGradient>
  </defs>
  {#if path.d}
    {#if area && path.points.length > 1}
      <path class="area" d="{path.d}L{path.points[path.points.length - 1]![0]} {height}L{path.points[0]![0]} {height}Z" fill="url(#g-{id})" />
    {/if}
    <path class="line" d={path.d} stroke-width={stroke} pathLength="1" />
    {#if last}<circle class="dot" cx={last[0]} cy={last[1]} r={stroke + 0.8} />{/if}
  {/if}
</svg>

<style>
  .fitbox {
    height: 0;
    width: 100%;
  }
  .sp.fit {
    margin-block-start: -0px;
    width: 100%;
  }
  .sp {
    display: block;
    overflow: visible;
    flex: none;
    /* scales down inside a narrow card (the viewBox keeps the aspect ratio) */
    max-width: 100%;
    height: auto;
  }
  .line {
    fill: none;
    stroke: var(--sp-color, var(--md-sys-color-primary));
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .dot {
    fill: var(--sp-color, var(--md-sys-color-primary));
    stroke: var(--md-sys-color-surface);
    stroke-width: 2;
  }
  [data-anim] .line {
    stroke-dasharray: 1;
    stroke-dashoffset: 1;
    animation: draw 600ms cubic-bezier(0.2, 0, 0, 1) forwards;
  }
  [data-anim] .area,
  [data-anim] .dot {
    opacity: 0;
    animation: pop 300ms 360ms ease-out forwards;
  }
  @keyframes draw {
    to {
      stroke-dashoffset: 0;
    }
  }
  @keyframes pop {
    to {
      opacity: 1;
    }
  }
</style>
