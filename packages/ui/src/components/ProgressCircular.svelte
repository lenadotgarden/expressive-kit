<script lang="ts">
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator } from '../motion/spring';
  import { clamp } from '../util';
  import { ringPath, waveAmplitude } from './wave';

  interface Props {
    value?: number;
    indeterminate?: boolean;
    wavy?: boolean;
    /** px (40 default, 48 large). */
    size?: number;
    label?: string;
    class?: string;
  }
  let { value = 0, indeterminate = false, wavy = false, size = 40, label, class: cls = '' }: Props = $props();

  const stroke = 4;
  const r = $derived((size - stroke) / 2 - 1.6);
  const n = $derived(Math.max(5, Math.round((2 * Math.PI * r) / 15)));
  let shown = $state(0);
  let amplitude = $state(0);
  let phase = $state(0);
  const vAnim = new SpringAnimator({ dampingRatio: 1, stiffness: 400 }, 0, (v) => {
    shown = v;
  });
  const aAnim = new SpringAnimator({ dampingRatio: 1, stiffness: 200 }, 0, (v) => {
    amplitude = v;
  });
  $effect(() => {
    const target = indeterminate ? 0.3 : clamp(value, 0, 1);
    if (motion.reduced) vAnim.snap(target);
    else vAnim.to(target);
  });
  $effect(() => {
    const want = wavy && !motion.reduced ? (indeterminate ? 1 : waveAmplitude(value)) : 0;
    if (motion.reduced) aAnim.snap(want);
    else aAnim.to(want);
  });
  $effect(() => {
    if (!wavy || motion.reduced) return;
    let raf = 0;
    let last = performance.now();
    const tick = (now: number) => {
      // ~30 fps is plenty for a 40 px ring
      if (now - last > 33) {
        phase = (phase + ((now - last) / 1000) * motion.speed * 0.5) % 1;
        last = now;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });

  const c = $derived(size / 2);
  const end = $derived(Math.max(0.0001, shown) * Math.PI * 2);
  const gapA = 0.28; // radians of gap around the head
  const prog = $derived(ringPath(c, c, r, 1.6 * amplitude, n, phase, 0, Math.min(end, Math.PI * 2 - 0.001)));
  const trackPath = $derived(
    shown >= 0.995 ? '' : ringPath(c, c, r, 0, n, 0, Math.min(Math.PI * 2, end + gapA * (r > 0 ? 1 : 0)), Math.PI * 2 - (shown > 0.001 ? gapA * 0.35 : 0)),
  );
</script>

<span
  class="pc {cls}"
  class:spin={indeterminate}
  style:--pc-size="{size}px"
  role="progressbar"
  aria-label={label}
  aria-valuemin={indeterminate ? undefined : 0}
  aria-valuemax={indeterminate ? undefined : 100}
  aria-valuenow={indeterminate ? undefined : Math.round(clamp(value, 0, 1) * 100)}
>
  <svg width={size} height={size} viewBox="0 0 {size} {size}" aria-hidden="true" focusable="false">
    {#if trackPath}<path d={trackPath} class="track" stroke-width={stroke} />{/if}
    {#if prog}<path d={prog} class="bar" stroke-width={stroke} />{/if}
  </svg>
</span>

<style>
  .pc {
    display: inline-grid;
    width: var(--pc-size);
    height: var(--pc-size);
    flex: none;
  }
  .spin svg {
    animation: spin 1.4s linear infinite;
  }
  svg {
    overflow: visible;
  }
  path {
    fill: none;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .track {
    stroke: var(--pc-track, var(--md-sys-color-secondary-container));
  }
  .bar {
    stroke: var(--pc-color, var(--md-sys-color-primary));
  }
  @keyframes spin {
    to {
      rotate: 360deg;
    }
  }
  :global(html[data-motion='reduced']) .spin svg {
    animation-duration: 6s;
  }
</style>
