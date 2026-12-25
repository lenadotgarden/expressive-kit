<script lang="ts">
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import { press } from '../motion/actions';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';
  import { contrastRatio } from '../tokens/color';

  interface Props {
    /** The colour to show (`#rrggbb`). */
    hex: string;
    /** Accessible name, e.g. "Mint". */
    label: string;
    selected?: boolean;
    onclick?: () => void;
    size?: number;
    class?: string;
  }
  let { hex, label, selected = false, onclick, size = 52, class: cls = '' }: Props = $props();
  const ink = $derived(contrastRatio(hex, '#ffffff') >= contrastRatio(hex, '#1b1b1f') ? '#ffffff' : '#1b1b1f');
</script>

<button
  type="button"
  class="cs hit {cls}"
  aria-label={label}
  aria-pressed={selected}
  data-selected={selected || undefined}
  style:--cs={hex}
  style:--cs-ink={ink}
  style:--cs-size="{size}px"
  onclick={() => {
    haptics.tick();
    onclick?.();
  }}
  use:press={{ haptic: false }}
>
  <ShapeMorph from="Circle" to="Cookie9Sided" morphed={selected} size={size} spring="defaultSpatial" />
  <span class="ck"><Icon name="check" size={Math.round(size * 0.46)} weight={700} /></span>
</button>

<style>
  .cs {
    position: relative;
    display: grid;
    place-items: center;
    width: max(var(--cs-size), 48px);
    height: max(var(--cs-size), 48px);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--cs);
    cursor: pointer;
    transition: scale var(--m3e-motion-fast-spatial-duration, 200ms) var(--m3e-motion-fast-spatial-easing, ease);
  }
  .cs > :global(.shape),
  .ck {
    grid-area: 1 / 1;
  }
  .cs:active,
  .cs:global([data-pressed]) {
    scale: 0.9;
  }
  .cs:focus-visible {
    outline: 3px solid var(--md-sys-color-primary);
    outline-offset: 3px;
    border-radius: 50%;
  }
  .ck {
    position: relative;
    display: grid;
    color: var(--cs-ink);
    opacity: 0;
    scale: 0.4;
    transition:
      opacity var(--m3e-motion-fast-effects-duration, 150ms) ease,
      scale var(--m3e-motion-default-spatial-duration, 300ms) var(--m3e-motion-default-spatial-easing, ease);
  }
  .cs[data-selected] .ck {
    opacity: 1;
    scale: 1;
  }
</style>
