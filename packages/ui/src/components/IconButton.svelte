<script lang="ts">
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';
  import { tooltip } from '../overlay/tooltip';
  import type { ControlSize } from '../tokens/shape';

  interface Props extends Omit<HTMLButtonAttributes, 'children' | 'class'> {
    icon: IconName;
    /** Required: icon-only controls need an accessible name. */
    label: string;
    selectedIcon?: IconName;
    variant?: 'standard' | 'filled' | 'tonal' | 'outlined';
    size?: ControlSize;
    shape?: 'round' | 'square';
    toggle?: boolean;
    selected?: boolean;
    class?: string;
    force?: string;
    /** The rendered element (for anchoring menus and popovers). */
    ref?: HTMLElement | null;
    /** Tooltip text; defaults to `label`. `false` turns the tooltip off (the label stays the accessible name). */
    tip?: string | false;
    /** Keyboard shortcut appended to the tooltip, e.g. "Ctrl K". */
    shortcut?: string;
    /** Wide or narrow variants change the width, not the height. */
    width?: 'default' | 'narrow' | 'wide';
  }
  let {
    icon,
    label,
    selectedIcon,
    variant = 'standard',
    size = 's',
    shape = 'round',
    toggle = false,
    selected = $bindable(false),
    width = 'default',
    tip,
    shortcut,
    disabled = false,
    type = 'button',
    class: cls = '',
    force,
    ref = $bindable(null),
    onclick,
    ...rest
  }: Props = $props();

  function handle(e: MouseEvent & { currentTarget: EventTarget & HTMLButtonElement }) {
    if (toggle) {
      selected = !selected;
      haptics.light();
    }
    (onclick as ((e: MouseEvent) => void) | undefined)?.(e);
  }
</script>

<button
  bind:this={ref}
  {...rest}
  {type}
  {disabled}
  aria-label={label}
  aria-pressed={toggle ? selected : undefined}
  class="ib sl hit {cls}"
  data-variant={variant}
  data-size={size}
  data-shape={shape}
  data-width={width}
  data-toggle={toggle || undefined}
  data-selected={toggle ? String(selected) : undefined}
  data-force={force}
  onclick={handle}
  use:press={{ disabled }}
  use:ripple={{ disabled, centered: true }}
  use:tooltip={{ text: tip === false ? '' : `${tip ?? label}${shortcut ? `  ${shortcut}` : ''}` }}
>
  <Icon name={selected && selectedIcon ? selectedIcon : icon} fill={toggle && selected} />
</button>

<style>
  .ib {
    --r-rest: calc(var(--h) / 2);
    --r: var(--r-rest);
    --bg: transparent;
    --fg: var(--md-sys-color-on-surface-variant);
    --bd: transparent;
    --icon-size: var(--icon);
    --w: var(--h);
    display: inline-grid;
    place-items: center;
    width: var(--w);
    height: var(--h);
    flex: none;
    border: var(--bw) solid var(--bd);
    border-start-start-radius: var(--r-ss, var(--r));
    border-start-end-radius: var(--r-se, var(--r));
    border-end-start-radius: var(--r-es, var(--r));
    border-end-end-radius: var(--r-ee, var(--r));
    background: var(--bg);
    color: var(--fg);
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-start-start-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-start-end-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-end-start-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      border-end-end-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .ib[data-width='narrow'] {
    --w: calc(var(--h) - 8px);
  }
  .ib[data-width='wide'] {
    --w: calc(var(--h) * 1.5);
  }
  .ib[data-size='xs'][data-width='narrow'] {
    --w: 28px;
  }
  .ib[data-shape='square'] {
    --r-rest: var(--r-sq);
  }
  .ib[data-toggle][data-selected='true'][data-shape='round'] {
    --r-rest: var(--r-sq);
  }
  .ib[data-toggle][data-selected='true'][data-shape='square'] {
    --r-rest: calc(var(--h) / 2);
  }
  .ib:is(:global([data-pressed]), :active, [data-force~='pressed']):not(:disabled) {
    --r: var(--r-pr);
    scale: 0.94;
  }
  .ib[data-variant='filled'] {
    --bg: var(--md-sys-color-primary);
    --fg: var(--md-sys-color-on-primary);
  }
  .ib[data-variant='filled'][data-toggle]:not([data-selected='true']) {
    --bg: var(--md-sys-color-surface-container-highest);
    --fg: var(--md-sys-color-on-surface-variant);
  }
  .ib[data-variant='tonal'] {
    --bg: var(--md-sys-color-secondary-container);
    --fg: var(--md-sys-color-on-secondary-container);
  }
  .ib[data-variant='tonal'][data-selected='true'] {
    --bg: var(--md-sys-color-secondary);
    --fg: var(--md-sys-color-on-secondary);
  }
  .ib[data-variant='outlined'] {
    --bd: var(--md-sys-color-outline-variant);
  }
  .ib[data-variant='outlined'][data-selected='true'] {
    --bg: var(--md-sys-color-inverse-surface);
    --fg: var(--md-sys-color-inverse-on-surface);
    --bd: transparent;
  }
  .ib[data-variant='standard'][data-selected='true'] {
    --fg: var(--md-sys-color-primary);
  }
  .ib:disabled {
    --bg: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
    --fg: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
  }
  .ib[data-variant='standard']:disabled,
  .ib[data-variant='outlined']:disabled {
    --bg: transparent;
  }
</style>
