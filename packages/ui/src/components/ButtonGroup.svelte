<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { ControlSize } from '../tokens/shape';

  interface Props {
    /** Connected groups share inner corners and are meant for selection (toggle buttons). */
    connected?: boolean;
    size?: ControlSize;
    label?: string;
    class?: string;
    children: Snippet;
  }
  let { connected = false, size = 's', label, class: cls = '', children }: Props = $props();
</script>

<!-- Pressed items nudge their neighbours (translate + scale, no layout), like the 15 % widening of the spec. -->
<div class="bg {cls}" class:connected data-size={size} role="group" aria-label={label}>
  {@render children()}
</div>

<style>
  .bg {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    flex-wrap: wrap;
  }
  .bg.connected {
    gap: 2px;
    flex-wrap: nowrap;
  }
  .bg > :global(*) {
    transition:
      translate var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .bg > :global([data-pressed]) {
    scale: 1.08 1;
  }
  .bg > :global(:has(+ [data-pressed])) {
    translate: -4px 0;
  }
  .bg > :global([data-pressed] + *) {
    translate: 4px 0;
  }
  :global([dir='rtl']) .bg > :global(:has(+ [data-pressed])) {
    translate: 4px 0;
  }
  :global([dir='rtl']) .bg > :global([data-pressed] + *) {
    translate: -4px 0;
  }

  /* Narrow screens: connected segments tighten their padding so a 4-5 item group fits 328 px. */
  @media (max-width: 480px) {
    .connected > :global(.btn) {
      min-width: 0;
      padding-inline: 10px;
    }
    .connected > :global(.btn[data-has-icon]) {
      padding-inline-start: 8px;
    }
  }

  /* connected: inner corners small, pressed inner extra-small, selected pill */
  .connected > :global(.btn),
  .connected > :global(.ib) {
    --out: calc(var(--h) / 2);
    --in: var(--md-sys-shape-corner-small);
    --r-ss: var(--in);
    --r-se: var(--in);
    --r-es: var(--in);
    --r-ee: var(--in);
  }
  .connected > :global([data-pressed]) {
    --in: var(--md-sys-shape-corner-extra-small);
  }
  .connected > :global([data-selected='true']) {
    --in: var(--out);
  }
  .connected > :global(:first-child) {
    --r-ss: var(--out);
    --r-es: var(--out);
  }
  .connected > :global(:last-child) {
    --r-se: var(--out);
    --r-ee: var(--out);
  }
  .connected > :global(:only-child) {
    --r-ss: var(--out);
    --r-es: var(--out);
    --r-se: var(--out);
    --r-ee: var(--out);
  }
</style>
