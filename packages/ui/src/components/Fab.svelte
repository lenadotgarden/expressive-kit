<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';

  interface Props extends Omit<HTMLButtonAttributes, 'children' | 'class'> {
    icon: IconName;
    /** Accessible name; also the visible text when `extended`. */
    label: string;
    size?: 'small' | 'baseline' | 'medium' | 'large';
    tone?: 'primary' | 'secondary' | 'tertiary' | 'surface';
    /** Extended FAB: label slides open. Collapses to the icon-only shape with a spring when false. */
    extended?: boolean;
    class?: string;
    force?: string;
  }
  let {
    icon,
    label,
    size = 'baseline',
    tone = 'primary',
    extended = false,
    type = 'button',
    disabled = false,
    class: cls = '',
    force,
    onclick,
    ...rest
  }: Props = $props();
</script>

<button
  {...rest}
  {type}
  {disabled}
  aria-label={extended ? undefined : label}
  class="fab sl hit {cls}"
  data-size={size}
  data-tone={tone}
  data-extended={extended}
  data-force={force}
  onclick={(e) => {
    haptics.light();
    (onclick as ((e: MouseEvent) => void) | undefined)?.(e);
  }}
  use:press={{ disabled }}
  use:ripple={{ disabled }}
>
  <Icon name={icon} />
  <span class="reveal" aria-hidden={!extended}><span class="text">{label}</span></span>
</button>

<style>
  .fab {
    --h: 56px;
    --r-rest: 16px;
    --r: var(--r-rest);
    --bg: var(--md-sys-color-primary-container);
    --fg: var(--md-sys-color-on-primary-container);
    --icon-size: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: var(--h);
    min-width: var(--h);
    padding-inline: calc((var(--h) - var(--icon-size)) / 2);
    border-radius: var(--r);
    background: var(--bg);
    color: var(--fg);
    box-shadow: var(--md-sys-elevation-3);
    font-size: 16px;
    font-weight: 700;
    letter-spacing: 0.15px;
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      box-shadow var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .fab[data-size='small'] { --h: 40px; --r-rest: 12px; --icon-size: 24px; }
  .fab[data-size='medium'] { --h: 80px; --r-rest: 20px; --icon-size: 28px; font-size: 22px; }
  .fab[data-size='large'] { --h: 96px; --r-rest: 28px; --icon-size: 36px; font-size: 24px; }
  .fab[data-tone='secondary'] { --bg: var(--md-sys-color-secondary-container); --fg: var(--md-sys-color-on-secondary-container); }
  .fab[data-tone='tertiary'] { --bg: var(--md-sys-color-tertiary-container); --fg: var(--md-sys-color-on-tertiary-container); }
  .fab[data-tone='surface'] { --bg: var(--md-sys-color-surface-container-high); --fg: var(--md-sys-color-primary); }
  .fab:is(:global([data-pressed]), :active, [data-force~='pressed']):not(:disabled) {
    --r: calc(var(--r-rest) * 0.6);
    scale: 0.95;
    box-shadow: var(--md-sys-elevation-1);
  }
  @media (hover: hover) {
    .fab:hover:not(:disabled) {
      box-shadow: var(--md-sys-elevation-4);
    }
  }
  .reveal {
    min-width: 0;
    display: grid;
    grid-template-columns: 0fr;
    transition: grid-template-columns var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing);
  }
  .text {
    overflow: hidden;
    white-space: nowrap;
    opacity: 0;
    padding-inline: 0;
    transition:
      opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      padding var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing);
  }
  .fab[data-extended='true'] {
    max-inline-size: 100%;
    padding-inline: calc((var(--h) - var(--icon-size)) / 2 + 2px) calc((var(--h) - var(--icon-size)) / 2);
    font-size: 15px;
    letter-spacing: 0;
  }
  .fab[data-extended='true'] .reveal {
    grid-template-columns: 1fr;
  }
  .fab[data-extended='true'] .text {
    opacity: 1;
    padding-inline-start: 10px;
    text-overflow: ellipsis;
  }
  .fab:disabled {
    --bg: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
    --fg: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
    box-shadow: none;
  }
</style>
