<script lang="ts">
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import { press } from '../motion/actions';

  interface Props {
    checked?: boolean;
    disabled?: boolean;
    /** Accessible name when there is no visible label. */
    label?: string;
    /** Show check / close glyphs inside the thumb. */
    icons?: boolean;
    class?: string;
    force?: string;
    onchange?: (checked: boolean) => void;
  }
  let { checked = $bindable(false), disabled = false, label, icons = true, class: cls = '', force, onchange }: Props = $props();
  function toggle() {
    if (disabled) return;
    checked = !checked;
    haptics.tick();
    onchange?.(checked);
  }
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  {disabled}
  class="sw hit {cls}"
  data-force={force}
  onclick={toggle}
  use:press={{ haptic: false }}
>
  <span class="track">
    <span class="thumb sl">
      {#if icons}<Icon name={checked ? 'check' : 'close'} size={16} weight={600} />{/if}
    </span>
  </span>
</button>

<style>
  .sw {
    display: inline-grid;
    place-items: center;
    width: 52px;
    height: 32px;
    flex: none;
    border-radius: 16px;
  }
  .track {
    position: relative;
    width: 52px;
    height: 32px;
    border-radius: 16px;
    border: 2px solid var(--md-sys-color-outline);
    background: var(--md-sys-color-surface-container-highest);
    transition:
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .thumb {
    --d: 16px;
    position: absolute;
    top: 50%;
    left: 6px;
    display: grid;
    place-items: center;
    width: var(--d);
    height: var(--d);
    margin-top: calc(var(--d) / -2 - 2px);
    border-radius: 50%;
    background: var(--md-sys-color-outline);
    color: transparent;
    translate: calc((var(--d) - 16px) / -2) 0;
    transition:
      width var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      height var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      margin var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      left var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      translate var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .thumb::before {
    inset: -12px;
    border-radius: 50%;
    color: var(--md-sys-color-on-surface);
  }
  .sw[aria-checked='true'] .track {
    background: var(--md-sys-color-primary);
    border-color: var(--md-sys-color-primary);
  }
  .sw[aria-checked='true'] .thumb {
    --d: 24px;
    left: 22px;
    background: var(--md-sys-color-on-primary);
    color: var(--md-sys-color-primary);
  }
  .sw[aria-checked='false'] .thumb {
    color: var(--md-sys-color-surface-container-highest);
  }
  .sw:is(:global([data-pressed]), :active, [data-force~='pressed']) .thumb {
    --d: 28px;
  }
  .sw[aria-checked='true']:is(:global([data-pressed]), :active, [data-force~='pressed']) .thumb {
    left: 20px;
  }
  .sw:is(:hover, [data-force~='hover']) .thumb::before {
    opacity: 0.08;
  }
  .sw:is(:focus-visible, [data-force~='focus']) .thumb::before {
    opacity: 0.1;
  }
  .sw[data-force~='focus'] {
    outline: 3px solid var(--kit-focus-ring);
    outline-offset: 2px;
  }
  .sw:disabled {
    opacity: 0.38;
  }
  .sw:disabled .track {
    background: var(--md-sys-color-surface-container-highest);
    border-color: var(--md-sys-color-on-surface);
  }
  .sw:disabled[aria-checked='true'] .track {
    background: var(--md-sys-color-on-surface);
  }
</style>
