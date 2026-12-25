<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';
  import type { ControlSize } from '../tokens/shape';
  import LoadingIndicator from './LoadingIndicator.svelte';

  interface Props extends Omit<HTMLButtonAttributes, 'children' | 'class'> {
    variant?: 'filled' | 'tonal' | 'elevated' | 'outlined' | 'text';
    size?: ControlSize;
    /** Resting shape. Toggle buttons swap to the other shape when selected. */
    shape?: 'round' | 'square';
    toggle?: boolean;
    selected?: boolean;
    icon?: IconName;
    trailingIcon?: IconName;
    loading?: boolean;
    href?: string;
    class?: string;
    /** Gallery only: force a visual state. */
    force?: string;
    /** The rendered element (for anchoring menus and popovers). */
    ref?: HTMLElement | null;
    children?: Snippet;
  }
  let {
    variant = 'filled',
    size = 's',
    shape = 'round',
    toggle = false,
    selected = $bindable(false),
    icon,
    trailingIcon,
    loading = false,
    href,
    disabled = false,
    type = 'button',
    class: cls = '',
    force,
    ref = $bindable(null),
    onclick,
    children,
    ...rest
  }: Props = $props();

  function handle(e: MouseEvent & { currentTarget: EventTarget & HTMLElement }) {
    if (disabled || loading) {
      e.preventDefault();
      return;
    }
    if (toggle) {
      selected = !selected;
      haptics.light();
    }
    (onclick as ((e: MouseEvent) => void) | undefined)?.(e);
  }
</script>

<svelte:element
  this={href ? 'a' : 'button'}
  bind:this={ref}
  {...rest}
  href={href && !disabled ? href : undefined}
  type={href ? undefined : type}
  disabled={href ? undefined : disabled}
  aria-disabled={disabled || undefined}
  aria-busy={loading || undefined}
  aria-pressed={toggle ? selected : undefined}
  role={href && disabled ? 'link' : undefined}
  class="btn sl hit {cls}"
  data-variant={variant}
  data-size={size}
  data-shape={shape}
  data-toggle={toggle || undefined}
  data-selected={toggle ? String(selected) : undefined}
  data-loading={loading || undefined}
  data-force={force}
  data-has-icon={icon || loading ? '' : undefined}
  onclick={handle}
  use:press={{ disabled: disabled || loading }}
  use:ripple={{ disabled: disabled || loading }}
>
  {#if loading}
    <LoadingIndicator size="var(--icon)" label="" />
  {:else if icon}
    <Icon name={icon} fill={toggle && selected} class="ico" />
  {/if}
  {#if children}<span class="label">{@render children()}</span>{/if}
  {#if trailingIcon}<Icon name={trailingIcon} class="ico" />{/if}
</svelte:element>

<style>
  .btn {
    --r-rest: calc(var(--h) / 2);
    --r: var(--r-rest);
    --bg: var(--md-sys-color-primary);
    --fg: var(--md-sys-color-on-primary);
    --bd: transparent;
    --icon-size: var(--icon);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--gap);
    height: var(--h);
    min-width: var(--h);
    padding-inline: var(--px);
    border: var(--bw) solid var(--bd);
    border-start-start-radius: var(--r-ss, var(--r));
    border-start-end-radius: var(--r-se, var(--r));
    border-end-start-radius: var(--r-es, var(--r));
    border-end-end-radius: var(--r-ee, var(--r));
    background: var(--bg);
    color: var(--fg);
    font-size: var(--fs);
    line-height: var(--lh);
    font-weight: 600;
    letter-spacing: 0.1px;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-start-start-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-start-end-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-end-start-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-end-end-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      box-shadow var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .btn[data-has-icon] {
    padding-inline-start: calc(var(--px) - var(--gap) / 2);
  }
  .label {
    position: relative;
    z-index: 1;
  }
  :global(.btn > .icon) {
    position: relative;
    z-index: 1;
  }

  /* shape: toggles swap round <-> square when selected, pressing morphs to the pressed corner */
  .btn[data-shape='square'] {
    --r-rest: var(--r-sq);
  }
  .btn[data-toggle][data-selected='true'][data-shape='round'] {
    --r-rest: var(--r-sq);
  }
  .btn[data-toggle][data-selected='true'][data-shape='square'] {
    --r-rest: calc(var(--h) / 2);
  }
  .btn:is(:global([data-pressed]), :active, [data-force~='pressed']):not(:disabled, [aria-disabled='true']) {
    --r: var(--r-pr);
    scale: 0.97;
  }
  .btn[data-size='l']:is(:global([data-pressed]), :active),
  .btn[data-size='xl']:is(:global([data-pressed]), :active) {
    scale: 0.985;
  }

  /* colour roles */
  .btn[data-variant='filled'][data-toggle]:not([data-selected='true']) {
    --bg: var(--md-sys-color-surface-container);
    --fg: var(--md-sys-color-on-surface-variant);
  }
  .btn[data-variant='tonal'] {
    --bg: var(--md-sys-color-secondary-container);
    --fg: var(--md-sys-color-on-secondary-container);
  }
  .btn[data-variant='tonal'][data-selected='true'] {
    --bg: var(--md-sys-color-secondary);
    --fg: var(--md-sys-color-on-secondary);
  }
  .btn[data-variant='elevated'] {
    --bg: var(--md-sys-color-surface-container-low);
    --fg: var(--md-sys-color-primary);
    box-shadow: var(--md-sys-elevation-1);
  }
  .btn[data-variant='elevated'][data-selected='true'] {
    --bg: var(--md-sys-color-primary);
    --fg: var(--md-sys-color-on-primary);
  }
  .btn[data-variant='elevated']:is(:global([data-pressed]), :active) {
    box-shadow: var(--md-sys-elevation-0);
  }
  @media (hover: hover) {
    .btn[data-variant='elevated']:hover:not(:disabled) {
      box-shadow: var(--md-sys-elevation-2);
    }
  }
  .btn[data-variant='outlined'] {
    --bg: transparent;
    --fg: var(--md-sys-color-on-surface-variant);
    --bd: var(--md-sys-color-outline-variant);
  }
  .btn[data-variant='outlined'][data-selected='true'] {
    --bg: var(--md-sys-color-inverse-surface);
    --fg: var(--md-sys-color-inverse-on-surface);
    --bd: transparent;
  }
  .btn[data-variant='text'] {
    --bg: transparent;
    --fg: var(--md-sys-color-primary);
    padding-inline: calc(var(--px) * 0.75);
  }

  /* disabled / loading */
  .btn:is(:disabled, [aria-disabled='true']) {
    --bg: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
    --fg: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
    --bd: transparent;
    box-shadow: none;
    cursor: default;
  }
  .btn[data-variant='outlined']:is(:disabled, [aria-disabled='true']) {
    --bg: transparent;
    --bd: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }
  .btn[data-variant='text']:is(:disabled, [aria-disabled='true']) {
    --bg: transparent;
  }
  .btn[data-loading] {
    cursor: progress;
  }
</style>
