<script lang="ts">
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator } from '../motion/spring';
  import { clamp } from '../util';
  import { waveAmplitude, wavePath } from './wave';

  interface Props {
    /** 0..1. Ignored when indeterminate. */
    value?: number;
    indeterminate?: boolean;
    wavy?: boolean;
    /** 4 dp stroke, `large` is the 10 dp tall variant. */
    large?: boolean;
    label?: string;
    class?: string;
  }
  let { value = 0, indeterminate = false, wavy = false, large = false, label, class: cls = '' }: Props = $props();

  const stroke = $derived(large ? 10 : 4);
  const amp = $derived(large ? 3 : 3);
  const height = $derived(large ? 18 : 14);
  let width = $state(240);
  let phase = $state(0);
  let amplitude = $state(0);
  let shown = $state(0);
  let visible = true;
  let host: HTMLElement | undefined = $state();

  const ampAnim = new SpringAnimator({ dampingRatio: 1, stiffness: 200 }, 0, (v) => {
    amplitude = v;
  });
  const valAnim = new SpringAnimator({ dampingRatio: 1, stiffness: 400 }, 0, (v) => {
    shown = v;
  });

  $effect(() => {
    const target = indeterminate ? 0 : clamp(value, 0, 1);
    if (motion.reduced) valAnim.snap(target);
    else {
      valAnim.setSpec({ dampingRatio: 1, stiffness: 400 * motion.speed * motion.speed });
      valAnim.to(target);
    }
  });
  $effect(() => {
    const want = wavy && !motion.reduced ? (indeterminate ? 1 : waveAmplitude(value)) : 0;
    if (motion.reduced) ampAnim.snap(want);
    else ampAnim.to(want);
  });

  // The wave travels at one wavelength per second; pauses when offscreen, static under reduced motion.
  $effect(() => {
    if (!wavy && !indeterminate) return;
    if (motion.reduced && !indeterminate) return;
    let raf = 0;
    let last = performance.now();
    let t = 0;
    const tick = (now: number) => {
      const dt = (now - last) / 1000;
      last = now;
      if (visible) {
        phase = (phase + dt * motion.speed) % 1;
        t = (t + dt * motion.speed) % 1.9;
        seg = t;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });
  let seg = $state(0);

  $effect(() => {
    if (!host || typeof IntersectionObserver === 'undefined') return;
    const io = new IntersectionObserver(([e]) => {
      visible = e?.isIntersecting ?? true;
    });
    io.observe(host);
    return () => io.disconnect();
  });

  const wl = $derived(indeterminate ? 20 : 40);
  const cy = $derived(height / 2);
  const inset = $derived(stroke / 2);
  const usable = $derived(Math.max(0, width - stroke));
  // indeterminate: a 40 % segment sweeping across with ease-in-out
  const range = $derived.by(() => {
    if (!indeterminate) return [0, shown] as const;
    const k = clamp(seg / 1.9, 0, 1);
    const e = k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2;
    const head = -0.35 + 1.7 * e;
    return [clamp(head, 0, 1), clamp(head + 0.35, 0, 1)] as const;
  });
  const gap = $derived(stroke * 0.9);
  const a0 = $derived(inset + range[0] * usable);
  const a1 = $derived(inset + range[1] * usable);
  const prog = $derived(
    wavePath(a0, Math.max(a0, a1), cy, amp * amplitude, wl, phase),
  );
  const trackA = $derived(
    indeterminate ? '' : `M${(a1 + (range[1] > 0.001 ? gap : 0)).toFixed(1)} ${cy}L${(width - inset).toFixed(1)} ${cy}`,
  );
  const trackB = $derived(indeterminate && range[0] > 0.001 ? `M${inset} ${cy}L${Math.max(inset, a0 - gap).toFixed(1)} ${cy}` : '');
  const trackC = $derived(indeterminate && range[1] < 0.999 ? `M${(a1 + gap).toFixed(1)} ${cy}L${(width - inset).toFixed(1)} ${cy}` : '');
  const showStop = $derived(!indeterminate && range[1] < 0.97);
</script>

<div
  bind:this={host}
  bind:clientWidth={width}
  class="pl {cls}"
  role="progressbar"
  aria-label={label}
  aria-valuemin={indeterminate ? undefined : 0}
  aria-valuemax={indeterminate ? undefined : 100}
  aria-valuenow={indeterminate ? undefined : Math.round(clamp(value, 0, 1) * 100)}
  style:height="{height}px"
>
  <svg {width} {height} viewBox="0 0 {width} {height}" aria-hidden="true" focusable="false">
    {#if trackA}<path d={trackA} class="track" stroke-width={stroke} />{/if}
    {#if trackB}<path d={trackB} class="track" stroke-width={stroke} />{/if}
    {#if trackC}<path d={trackC} class="track" stroke-width={stroke} />{/if}
    {#if prog && range[1] - range[0] > 0.001}<path d={prog} class="bar" stroke-width={stroke} />{/if}
    {#if showStop}<circle cx={width - inset} {cy} r={Math.min(2, stroke / 2)} class="stop" />{/if}
  </svg>
</div>

<style>
  .pl {
    width: 100%;
    min-width: 48px;
    display: block;
    overflow: hidden;
    contain: layout paint;
  }
  svg {
    display: block;
  }
  path {
    fill: none;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .track {
    stroke: var(--pl-track, var(--md-sys-color-secondary-container));
  }
  .bar {
    stroke: var(--pl-color, var(--md-sys-color-primary));
  }
  .stop {
    fill: var(--pl-color, var(--md-sys-color-primary));
  }
</style>
