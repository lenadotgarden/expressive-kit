<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';

  interface Props extends Omit<HTMLButtonAttributes, 'children' | 'class'> {
    kind?: 'assist' | 'filter' | 'input' | 'suggestion';
    icon?: IconName;
    selected?: boolean;
    elevated?: boolean;
    /** input chips: show a remove button. */
    onremove?: () => void;
    removeLabel?: string;
    /** Accent for area chips etc.: any CSS colour for the dot / selected container. */
    class?: string;
    force?: string;
    children: Snippet;
  }
  let {
    kind = 'assist',
    icon,
    selected = $bindable(false),
    elevated = false,
    onremove,
    removeLabel,
    disabled = false,
    type = 'button',
    class: cls = '',
    force,
    onclick,
    children,
    ...rest
  }: Props = $props();
  const isFilter = $derived(kind === 'filter');
</script>

<span class="chip-wrap {cls}" data-kind={kind}>
  <button
    {...rest}
    {type}
    {disabled}
    aria-pressed={isFilter ? selected : undefined}
    class="chip sl hit"
    class:elevated
    data-kind={kind}
    data-selected={isFilter ? String(selected) : undefined}
    data-removable={onremove ? '' : undefined}
    data-force={force}
    onclick={(e) => {
      if (isFilter) {
        selected = !selected;
        haptics.tick();
      }
      (onclick as ((e: MouseEvent) => void) | undefined)?.(e);
    }}
    use:press={{ disabled }}
    use:ripple={{ disabled }}
  >
    {#if isFilter}
      <span class="lead" data-on={selected || !!icon}><Icon name={selected ? 'check' : (icon ?? 'check')} size={18} fill={selected} /></span>
    {:else if icon}
      <Icon name={icon} size={18} />
    {/if}
    <span class="label">{@render children()}</span>
  </button>
  {#if onremove}
    <button
      type="button"
      class="x sl hit"
      aria-label={removeLabel ?? uiLabels.remove}
      {disabled}
      onclick={() => {
        haptics.tick();
        onremove();
      }}
      use:press
    >
      <Icon name="close" size={18} />
    </button>
  {/if}
</span>

<style>
  .chip-wrap {
    min-width: 0;
    max-inline-size: 100%;
    display: inline-flex;
    align-items: center;
    position: relative;
  }
  .chip {
    min-width: 0;
    max-inline-size: 100%;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding-inline: 16px;
    border: 1px solid var(--md-sys-color-outline-variant);
    border-radius: var(--chip-r, 8px);
    background: transparent;
    color: var(--md-sys-color-on-surface-variant);
    font-size: 14px;
    line-height: 20px;
    font-weight: 600;
    letter-spacing: 0.1px;
    white-space: nowrap;
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chip:is(:global([data-pressed]), :active) {
    --chip-r: 4px;
    scale: 0.96;
  }
  .chip[data-kind='assist'],
  .chip[data-kind='suggestion'] {
    color: var(--md-sys-color-on-surface);
  }
  .chip :global(.icon) {
    color: var(--md-sys-color-primary);
  }
  .chip.elevated {
    border-color: transparent;
    background: var(--md-sys-color-surface-container-low);
    box-shadow: var(--md-sys-elevation-1);
  }
  .chip[data-selected='true'] {
    background: var(--md-sys-color-secondary-container);
    color: var(--md-sys-color-on-secondary-container);
    border-color: transparent;
    --chip-r: 16px;
  }
  .chip[data-selected='true'] :global(.icon) {
    color: inherit;
  }
  .chip[data-removable] {
    padding-inline-end: 34px;
  }
  .lead {
    display: grid;
    width: 0;
    margin-inline-end: -8px;
    overflow: hidden;
    opacity: 0;
    transition:
      width var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      margin var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .lead[data-on='true'] {
    width: 18px;
    margin-inline-end: 0;
    opacity: 1;
  }
  .x {
    position: absolute;
    inset-inline-end: 4px;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    color: var(--md-sys-color-on-surface-variant);
  }
  .chip:disabled,
  .x:disabled {
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
    border-color: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }
</style>
