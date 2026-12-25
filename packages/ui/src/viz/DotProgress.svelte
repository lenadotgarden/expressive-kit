<script lang="ts">
  import { motion } from '../motion/settings.svelte';

  interface Props {
    /** Filled dots. */
    value: number;
    total: number;
    /** Accessible text, e.g. "1 of 3 logs". */
    label: string;
    size?: number;
    class?: string;
  }
  let { value, total, label, size = 14, class: cls = '' }: Props = $props();
</script>

<span class="dp {cls}" role="img" aria-label={label} style:--dp={`${size}px`} data-anim={!motion.reduced || undefined}>
  {#each { length: total } as _, i (i)}
    <span class="d" class:on={i < value} style:--i={i}></span>
  {/each}
</span>

<style>
  .dp {
    display: inline-flex;
    gap: calc(var(--dp) * 0.6);
    align-items: center;
  }
  .d {
    width: var(--dp);
    height: var(--dp);
    border-radius: 50%;
    box-shadow: inset 0 0 0 2px var(--md-sys-color-outline);
    transition: background-color var(--m3e-motion-default-effects-duration, 200ms) var(--m3e-motion-default-effects-easing, ease);
  }
  .d.on {
    background: var(--md-sys-color-primary);
    box-shadow: none;
  }
  [data-anim] .d.on {
    animation: dpop var(--m3e-motion-default-spatial-duration, 400ms) var(--m3e-motion-default-spatial-easing, ease) both;
    animation-delay: calc(var(--i) * 90ms);
  }
  @keyframes dpop {
    from {
      scale: 0.2;
    }
    to {
      scale: 1;
    }
  }
</style>
