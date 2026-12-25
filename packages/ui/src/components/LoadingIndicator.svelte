<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { loadingIndicatorShapes } from '@kyralabs/m3e-shapes';
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator } from '../motion/spring';

  interface Props {
    /** px number or any CSS length. Container is square. */
    size?: number | string;
    /** Container in primary-container with the shape in on-primary-container. */
    contained?: boolean;
    label?: string;
    class?: string;
  }
  let { size = 48, contained = false, label, class: cls = '' }: Props = $props();

  // Compose: active shape 38 dp inside a 48 dp container, 7 shapes, 650 ms per morph, 4666 ms per turn.
  const shapes = loadingIndicatorShapes(null, true, 38 / 48);
  const count = shapes.morphs.length;
  let idx = $state(0);
  let p = $state(0);
  const anim = new SpringAnimator({ dampingRatio: 0.6, stiffness: 200 }, 0, (v) => {
    p = v;
  });

  $effect(() => {
    if (motion.reduced) {
      anim.snap(0);
      return;
    }
    const tick = () => {
      idx = (idx + 1) % count;
      anim.snap(0);
      anim.setSpec({ dampingRatio: 0.6, stiffness: 200 * motion.speed * motion.speed });
      anim.to(1);
    };
    const id = setInterval(tick, 650 / motion.speed);
    return () => {
      clearInterval(id);
      anim.stop();
    };
  });

  const d = $derived(shapes.pathData(idx, p, 48));
  const px = $derived(typeof size === 'number' ? `${size}px` : size);
</script>

<span
  class="li {cls}"
  class:contained
  style:--li-size={px}
  role="progressbar"
  aria-label={label === '' ? undefined : (label ?? uiLabels.loading)}
  aria-hidden={label === '' ? 'true' : undefined}
  aria-busy="true"
>
  <svg viewBox="0 0 48 48" class="loop" aria-hidden="true" focusable="false"><path {d} fill="currentColor" /></svg>
</span>

<style>
  .li {
    display: inline-grid;
    place-items: center;
    width: var(--li-size);
    height: var(--li-size);
    flex: none;
    color: var(--md-sys-color-primary);
    border-radius: 50%;
  }
  .contained {
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
  }
  svg {
    width: 100%;
    height: 100%;
    animation: turn 4666ms linear infinite;
  }
  @keyframes turn {
    to {
      rotate: 360deg;
    }
  }
</style>
