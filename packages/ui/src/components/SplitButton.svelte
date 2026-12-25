<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';
  import type { ControlSize } from '../tokens/shape';
  import Menu, { type MenuItem } from './Menu.svelte';

  interface Props {
    label: string;
    icon?: IconName;
    items: MenuItem[];
    variant?: 'filled' | 'tonal' | 'outlined' | 'elevated';
    size?: ControlSize;
    menuLabel?: string;
    disabled?: boolean;
    onclick?: (e: MouseEvent) => void;
    class?: string;
  }
  let { label, icon, items, variant = 'filled', size = 's', menuLabel, disabled = false, onclick, class: cls = '' }: Props = $props();
  let open = $state(false);
  let trigger: HTMLButtonElement | undefined = $state();
</script>

<div class="split {cls}" data-variant={variant} data-size={size} data-open={open}>
  <button type="button" class="lead sl hit" {disabled} {onclick} use:press use:ripple={{ disabled }}>
    {#if icon}<Icon name={icon} />{/if}
    <span>{label}</span>
  </button>
  <button
    bind:this={trigger}
    type="button"
    class="trail sl hit"
    {disabled}
    aria-label={menuLabel ?? uiLabels.moreOptions}
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={() => (open = !open)}
    use:press
    use:ripple={{ disabled, centered: true }}
  >
    <Icon name="keyboard_arrow_down" class="chev" />
  </button>
  <Menu bind:open anchor={trigger} {items} placement="bottom-end" label={menuLabel ?? uiLabels.moreOptions} />
</div>

<style>
  .split {
    --bg: var(--md-sys-color-primary);
    --fg: var(--md-sys-color-on-primary);
    --bd: transparent;
    --icon-size: var(--icon);
    display: inline-flex;
    gap: 2px;
    height: var(--h);
    color: var(--fg);
  }
  .split[data-variant='tonal'] { --bg: var(--md-sys-color-secondary-container); --fg: var(--md-sys-color-on-secondary-container); }
  .split[data-variant='elevated'] { --bg: var(--md-sys-color-surface-container-low); --fg: var(--md-sys-color-primary); }
  .split[data-variant='outlined'] { --bg: transparent; --fg: var(--md-sys-color-on-surface-variant); --bd: var(--md-sys-color-outline-variant); }
  .lead,
  .trail {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--gap);
    height: var(--h);
    background: var(--bg);
    color: var(--fg);
    border: var(--bw) solid var(--bd);
    font-size: var(--fs);
    line-height: var(--lh);
    font-weight: 600;
    letter-spacing: 0.1px;
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .lead {
    padding-inline: var(--px);
    border-radius: calc(var(--h) / 2) 4px 4px calc(var(--h) / 2);
  }
  .trail {
    width: calc(var(--h) * 0.9);
    border-radius: 4px calc(var(--h) / 2) calc(var(--h) / 2) 4px;
  }
  :global([dir='rtl']) .lead { border-radius: 4px calc(var(--h) / 2) calc(var(--h) / 2) 4px; }
  :global([dir='rtl']) .trail { border-radius: calc(var(--h) / 2) 4px 4px calc(var(--h) / 2); }
  .lead:is(:global([data-pressed]), :active) { border-start-end-radius: 2px; border-end-end-radius: 2px; scale: 0.98; }
  .trail:is(:global([data-pressed]), :active) { scale: 0.94; }
  /* open: the trailing part becomes a circle and the chevron turns */
  .split[data-open='true'] .trail {
    width: var(--h);
    border-radius: 50%;
  }
  .split :global(.chev) {
    transition: rotate var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .split[data-open='true'] :global(.chev) {
    rotate: 180deg;
  }
  .lead:disabled,
  .trail:disabled {
    background: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
  }
</style>
