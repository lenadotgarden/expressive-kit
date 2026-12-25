<script lang="ts">
  import type { IconName } from './names';

  interface Props {
    name: IconName;
    /** px. Omit to inherit `--icon-size` from the parent (default 24). */
    size?: number;
    /** FILL axis 0..1 (animated). `true` = 1. */
    fill?: boolean | number;
    /** wght axis 300..700 (animated). */
    weight?: number;
    /** Accessible name. Omit for decorative icons (aria-hidden). */
    label?: string;
    /** Flip horizontally in right-to-left layouts (arrows, chevrons). */
    mirror?: boolean;
    class?: string;
  }
  let { name, size, fill = false, weight = 400, label, mirror = false, class: cls = '' }: Props = $props();
  const f = $derived(typeof fill === 'number' ? fill : fill ? 1 : 0);
</script>

<span
  class="icon {cls}"
  data-mirror={mirror || undefined}
  style:--icon-fill={f}
  style:--icon-wght={weight}
  style:--icon-size={size ? `${size}px` : undefined}
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}>{name}</span
>

<style>
  @property --icon-fill {
    syntax: '<number>';
    inherits: true;
    initial-value: 0;
  }
  @property --icon-wght {
    syntax: '<number>';
    inherits: true;
    initial-value: 400;
  }
  .icon {
    font-family: 'Material Symbols Rounded';
    font-weight: 400;
    font-style: normal;
    font-size: var(--icon-size, 24px);
    line-height: 1;
    letter-spacing: normal;
    text-transform: none;
    display: inline-block;
    width: 1em;
    height: 1em;
    overflow: hidden;
    white-space: nowrap;
    direction: ltr;
    flex: none;
    user-select: none;
    -webkit-user-select: none;
    font-feature-settings: 'liga';
    -webkit-font-feature-settings: 'liga';
    -webkit-font-smoothing: antialiased;
    font-variation-settings:
      'FILL' var(--icon-fill),
      'wght' var(--icon-wght);
    transition:
      --icon-fill var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      --icon-wght var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  :global([dir='rtl']) .icon:where([data-mirror]) {
    scale: -1 1;
  }
</style>
