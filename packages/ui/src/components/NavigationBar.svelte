<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';
  import Badge from './Badge.svelte';

  export interface NavItem {
    id: string;
    label: string;
    icon: IconName;
    badge?: number | string | true;
    href?: string;
  }
  interface Props {
    items: NavItem[];
    value?: string;
    label?: string;
    /** `all` shows every label (default), `active` only the selected one. */
    labels?: 'all' | 'active';
    onchange?: (id: string) => void;
    /** Phone layout: attached to the bottom edge, full width, large radius on the TOP corners only, blurred surface. */
    attached?: boolean;
    class?: string;
  }
  let { items, value = $bindable(), label, labels = 'all', onchange, attached = false, class: cls = '' }: Props = $props();
</script>

<nav class="nb {cls}" class:attached aria-label={label ?? uiLabels.primaryNav} data-labels={labels}>
  {#each items as it (it.id)}
    {@const on = it.id === value}
    <a
      class="item hit"
      href={it.href ?? `#${it.id}`}
      aria-current={on ? 'page' : undefined}
      onclick={(e) => {
        if (!it.href) e.preventDefault();
        value = it.id;
        onchange?.(it.id);
      }}
      use:press={{ haptic: 'tick' }}
    >
      <span class="pill sl" class:on use:ripple={{ centered: true }}>
        <Icon name={it.icon} size={24} fill={on} weight={on ? 500 : 400} />
        {#if it.badge !== undefined}
          <span class="bdg"><Badge value={it.badge === true ? undefined : it.badge} tone="primary" label={typeof it.badge === 'number' ? `${it.badge} new` : undefined} /></span>
        {/if}
      </span>
      <span class="lbl" class:on>{it.label}</span>
    </a>
  {/each}
</nav>

<style>
  .nb {
    display: flex;
    justify-content: space-around;
    gap: 4px;
    padding: 12px 8px 16px;
    min-height: 80px;
    background: var(--md-sys-color-surface-container);
    padding-bottom: calc(16px + env(safe-area-inset-bottom, 0px));
  }
  /* M3 Expressive attached bar: flush with the bottom and side edges, large radius on the top corners only, translucent
     surface with blur and a soft upward elevation. The safe area is padding INSIDE the bar (home indicator). */
  .nb.attached {
    min-height: calc(72px + env(safe-area-inset-bottom, 0px));
    padding: 8px max(6px, env(safe-area-inset-right, 0px)) calc(8px + env(safe-area-inset-bottom, 0px)) max(6px, env(safe-area-inset-left, 0px));
    border-radius: 28px 28px 0 0;
    background: color-mix(in srgb, var(--md-sys-color-surface-container-high) 90%, transparent);
    -webkit-backdrop-filter: blur(20px) saturate(1.3);
    backdrop-filter: blur(20px) saturate(1.3);
    box-shadow:
      0 -4px 20px rgb(0 0 0 / 0.12),
      0 -1px 3px rgb(0 0 0 / 0.1),
      inset 0 1px 0 color-mix(in srgb, var(--md-sys-color-outline-variant) 55%, transparent);
    justify-content: space-between;
  }
  :global([data-theme='dark']) .nb.attached,
  :global(.dark) .nb.attached {
    box-shadow:
      0 -6px 24px rgb(0 0 0 / 0.5),
      inset 0 1px 0 color-mix(in srgb, var(--md-sys-color-outline-variant) 70%, transparent);
  }
  .nb.attached .item {
    gap: 2px;
    max-width: none;
  }
  .nb.attached .pill {
    width: 60px;
    height: 30px;
    border-radius: 15px;
  }
  .item {
    flex: 1;
    min-width: 0;
    max-width: 120px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    color: var(--md-sys-color-on-surface-variant);
    text-decoration: none;
    -webkit-user-drag: none;
  }
  .pill {
    position: relative;
    display: grid;
    place-items: center;
    width: 64px;
    height: 32px;
    border-radius: 16px;
    color: inherit;
    transition:
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  /* the active pill grows from a dot: scale on the spatial spring, colour on the effects spring */
  .pill::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--md-sys-color-primary-container);
    scale: 0.3 0.8;
    opacity: 0;
    z-index: -1;
    transition:
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .pill.on::after {
    scale: 1 1;
    opacity: 1;
  }
  .pill.on {
    color: var(--md-sys-color-on-primary-container);
  }
  .item:is(:global([data-pressed]), :active) .pill {
    border-radius: 12px;
  }
  .pill :global(.icon) {
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .item:is(:global([data-pressed]), :active) .pill :global(.icon) {
    scale: 0.88;
  }
  .bdg {
    position: absolute;
    top: 2px;
    inset-inline-end: 14px;
  }
  .lbl {
    font-size: 12px;
    line-height: 16px;
    letter-spacing: 0;
    font-weight: 650;
    text-align: center;
    max-inline-size: 100%;
    text-wrap: balance;
    overflow-wrap: normal;
    hyphens: manual;
  }
  .lbl.on {
    color: var(--md-sys-color-on-surface);
  }
  /* hidden visually but kept for assistive tech: the link still needs its name */
  [data-labels='active'] .lbl:not(.on) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
