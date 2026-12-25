<script lang="ts">
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import type { MaterialShapeName } from '../shapes/morph';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';

  interface Props {
    name?: string;
    src?: string;
    icon?: IconName;
    size?: number;
    /** Any Material shape; Circle renders with plain border-radius. */
    shape?: MaterialShapeName;
    bg?: string;
    fg?: string;
    class?: string;
  }
  let { name = '', src, icon, size = 40, shape = 'Circle', bg, fg, class: cls = '' }: Props = $props();
  const initials = $derived(
    name
      .trim()
      .split(/\s+/)
      .slice(0, 2)
      .map((w) => w[0]?.toUpperCase() ?? '')
      .join(''),
  );
</script>

{#snippet inner()}
  {#if src}<img {src} alt={name} />{:else if icon}<Icon name={icon} size={Math.round(size * 0.55)} />{:else}<span class="ini">{initials}</span>{/if}
{/snippet}

{#if shape === 'Circle'}
  <span class="av {cls}" style:--av-size="{size}px" style:--av-bg={bg} style:--av-fg={fg} role={name ? 'img' : undefined} aria-label={name || undefined}>
    {@render inner()}
  </span>
{:else}
  <span class="av ring {cls}" style:--av-size="{size}px" style:--av-bg={bg} style:--av-fg={fg} role={name ? 'img' : undefined} aria-label={name || undefined}>
    <ShapeMorph from={shape} to={shape} mode="clip" {size}>{@render inner()}</ShapeMorph>
  </span>
{/if}

<style>
  .av {
    --shape-bg: var(--av-bg, var(--md-sys-color-primary-container));
    display: inline-grid;
    place-items: center;
    width: var(--av-size);
    height: var(--av-size);
    flex: none;
    border-radius: 50%;
    overflow: hidden;
    background: var(--av-bg, var(--md-sys-color-primary-container));
    color: var(--av-fg, var(--md-sys-color-on-primary-container));
    font-size: calc(var(--av-size) * 0.4);
    font-weight: 700;
    line-height: 1;
    letter-spacing: 0.02em;
    --icon-size: calc(var(--av-size) * 0.55);
  }
  .av.ring {
    overflow: visible;
    background: none;
  }
  .av.ring :global(.clipped) {
    color: var(--av-fg, var(--md-sys-color-on-primary-container));
    font-size: calc(var(--av-size) * 0.4);
    font-weight: 700;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
