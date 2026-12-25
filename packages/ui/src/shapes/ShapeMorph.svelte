<script lang="ts">
  import type { Snippet } from 'svelte';
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator, type MotionTokenName } from '../motion/spring';
  import { type MaterialShapeName, shapePath } from './morph';

  interface Props {
    from?: MaterialShapeName;
    to?: MaterialShapeName;
    /** Target state: false = `from`, true = `to`. Animated with a spring (snaps under reduced motion). */
    morphed?: boolean;
    /** Controlled progress (0..1, may overshoot). Overrides `morphed`. */
    progress?: number;
    size?: number | string;
    /** Spring token driving `morphed`. */
    spring?: MotionTokenName;
    /** Degrees; animated with the same spring when `morphed` changes (see `spin`). */
    rotate?: number;
    /** `fill`: draws the shape as an SVG fill (default). `clip`: clips the children to the shape. */
    mode?: 'fill' | 'clip';
    label?: string;
    class?: string;
    children?: Snippet;
  }
  let {
    from = 'Circle',
    to = 'Cookie9Sided',
    morphed = false,
    progress,
    size = 48,
    spring = 'fastSpatial',
    rotate = 0,
    mode = 'fill',
    label,
    class: cls = '',
    children,
  }: Props = $props();

  const id = $props.id();
  let p = $state(0);
  let first = true;
  const anim = new SpringAnimator(motion.spring('fastSpatial'), 0, (v) => {
    p = v;
  });
  let lastTarget = 0;

  $effect(() => {
    if (progress !== undefined) {
      anim.stop();
      p = progress;
      return;
    }
    const target = morphed ? 1 : 0;
    if (first) {
      first = false;
      lastTarget = target;
      anim.snap(target);
      return;
    }
    if (target === lastTarget) return;
    lastTarget = target;
    if (motion.reduced) {
      anim.snap(target);
    } else {
      anim.setSpec(motion.spring(spring));
      anim.to(target);
    }
  });

  $effect(() => () => anim.stop());

  const d = $derived(shapePath(from, to, p));
  const px = $derived(typeof size === 'number' ? `${size}px` : size);
</script>

<span
  class="shape {mode} {cls}"
  style:--shape-size={px}
  style:--shape-rotate="{rotate}deg"
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : children ? undefined : 'true'}
>
  {#if mode === 'clip'}
    <svg class="defs" width="0" height="0" aria-hidden="true" focusable="false">
      <clipPath id="clip-{id}" clipPathUnits="objectBoundingBox"><path {d} /></clipPath>
    </svg>
    <span class="clipped" style:clip-path="url(#clip-{id})">{@render children?.()}</span>
  {:else}
    <svg viewBox="0 0 1 1" aria-hidden="true" focusable="false"><path {d} fill="currentColor" /></svg>
    {#if children}<span class="content">{@render children()}</span>{/if}
  {/if}
</span>

<style>
  .shape {
    position: relative;
    display: inline-grid;
    place-items: center;
    width: var(--shape-size);
    height: var(--shape-size);
    flex: none;
    rotate: var(--shape-rotate);
    transition: rotate var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing);
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
  }
  .defs {
    width: 0;
    height: 0;
  }
  .content {
    position: relative;
    display: grid;
    place-items: center;
    rotate: calc(var(--shape-rotate) * -1);
  }
  .clipped {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    background: var(--shape-bg, currentColor);
    overflow: hidden;
  }
</style>
