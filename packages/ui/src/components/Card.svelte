<script lang="ts">
  import type { Snippet } from 'svelte';
  import { press, ripple } from '../motion/actions';
  import type { CornerToken } from '../tokens/shape';

  interface Props {
    variant?: 'elevated' | 'filled' | 'outlined';
    /** Makes the whole card one button (or a link with `href`). */
    interactive?: boolean;
    href?: string;
    onclick?: (e: MouseEvent) => void;
    radius?: Exclude<CornerToken, 'none' | 'full'>;
    selected?: boolean;
    label?: string;
    class?: string;
    force?: string;
    children: Snippet;
  }
  let {
    variant = 'filled',
    interactive = false,
    href,
    onclick,
    radius = 'large-increased',
    selected = false,
    label,
    class: cls = '',
    force,
    children,
  }: Props = $props();
  const tag = $derived(href ? 'a' : interactive || onclick ? 'button' : 'div');
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<svelte:element
  this={tag}
  class="card {cls}"
  class:sl={tag !== 'div'}
  class:hit={tag !== 'div'}
  data-variant={variant}
  data-selected={selected || undefined}
  data-interactive={tag !== 'div' || undefined}
  data-force={force}
  style:--card-r="var(--md-sys-shape-corner-{radius})"
  href={href}
  type={tag === 'button' ? 'button' : undefined}
  aria-label={label}
  aria-pressed={tag === 'button' && selected ? true : undefined}
  {onclick}
  use:press={{ disabled: tag === 'div', haptic: false }}
  use:ripple={{ disabled: tag === 'div' }}
>
  {@render children()}
</svelte:element>

<style>
  .card {
    --bg: var(--md-sys-color-surface-container-highest);
    display: block;
    width: 100%;
    text-align: start;
    text-decoration: none;
    color: var(--md-sys-color-on-surface);
    background: var(--bg);
    border: 1px solid transparent;
    border-radius: var(--card-r);
    padding: 16px;
    transition:
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      box-shadow var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .card[data-variant='elevated'] {
    --bg: var(--md-sys-color-surface-container-low);
    box-shadow: var(--md-sys-elevation-1);
  }
  .card[data-variant='outlined'] {
    --bg: var(--md-sys-color-surface);
    border-color: var(--md-sys-color-outline-variant);
  }
  .card[data-selected] {
    --bg: var(--md-sys-color-secondary-container);
    color: var(--md-sys-color-on-secondary-container);
  }
  .card[data-interactive]:is(:global([data-pressed]), :active, [data-force~='pressed']) {
    scale: 0.98;
    border-radius: calc(var(--card-r) * 0.75);
  }
  @media (hover: hover) {
    .card[data-variant='elevated'][data-interactive]:hover {
      box-shadow: var(--md-sys-elevation-2);
    }
  }
</style>
