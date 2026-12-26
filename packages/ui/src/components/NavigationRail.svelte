<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import type { Snippet } from 'svelte';
  import Icon from '../icons/Icon.svelte';
  import { press, ripple } from '../motion/actions';
  import Badge from './Badge.svelte';
  import IconButton from './IconButton.svelte';
  import type { NavItem } from './NavigationBar.svelte';

  interface Props {
    items: NavItem[];
    value?: string;
    label?: string;
    /** Expanded rail shows labels beside icons and a wider active pill. */
    expanded?: boolean;
    /** Slot for a FAB / extended FAB at the top. */
    top?: Snippet<[boolean]>;
    onchange?: (id: string) => void;
    class?: string;
  }
  let { items, value = $bindable(), label, expanded = $bindable(false), top, onchange, class: cls = '' }: Props = $props();
</script>

<nav class="rail {cls}" aria-label={label ?? uiLabels.primaryNav} data-expanded={expanded}>
  <div class="menu">
    <IconButton icon={expanded ? 'menu' : 'menu'} label={expanded ? uiLabels.collapseNav : uiLabels.expandNav} toggle bind:selected={expanded} aria-expanded={expanded} variant="standard" />
  </div>
  {#if top}<div class="top">{@render top(expanded)}</div>{/if}
  <div class="items">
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
        <span class="pill sl" class:on use:ripple>
          <Icon name={it.icon} fill={on} weight={on ? 500 : 400} />
          {#if !expanded && it.badge !== undefined}
            <span class="bdg"><Badge value={it.badge === true ? undefined : it.badge} /></span>
          {/if}
          <span class="lbl" class:on>{it.label}</span>
          {#if expanded && it.badge !== undefined && it.badge !== true}<span class="cnt">{it.badge}</span>{/if}
        </span>
        {#if !expanded}<span class="slbl" class:on>{it.label}</span>{/if}
      </a>
    {/each}
  </div>
</nav>

<style>
  .rail {
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: 96px;
    min-height: 100%;
    padding: 12px 20px 20px;
    background: var(--md-sys-color-surface);
    transition: width var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing);
  }
  .rail[data-expanded='true'] {
    width: 240px;
    padding-inline: 16px;
  }
  .menu,
  .top {
    display: flex;
    /* collapsed: the menu button, the app mark and the action button share the axis of the item pills */
    justify-content: center;
  }
  .rail[data-expanded='true'] .menu {
    justify-content: flex-start;
    padding-inline-start: 2px;
  }
  .rail[data-expanded='true'] .top {
    justify-content: flex-start;
  }
  .items {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .item {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    text-decoration: none;
    color: var(--md-sys-color-on-surface-variant);
  }
  .pill {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
    width: 56px;
    height: 32px;
    border-radius: 16px;
    transition:
      width var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing),
      height var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .pill::after {
    content: '';
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: inherit;
    background: var(--md-sys-color-primary-container);
    scale: 0.3 0.8;
    opacity: 0;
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
  [data-expanded='true'] .item {
    align-items: stretch;
  }
  [data-expanded='true'] .pill {
    width: 100%;
    height: 56px;
    justify-content: flex-start;
    padding-inline: 16px;
    border-radius: 28px;
  }
  .lbl {
    display: none;
    flex: 1;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: 0.1px;
    text-align: start;
  }
  [data-expanded='true'] .lbl {
    display: block;
  }
  .cnt {
    font-size: 12px;
    font-weight: 700;
  }
  .slbl {
    font-size: 12px;
    line-height: 16px;
    font-weight: 600;
    letter-spacing: 0.5px;
  }
  .slbl.on {
    color: var(--md-sys-color-on-surface);
    font-weight: 700;
  }
  .bdg {
    position: absolute;
    top: 0;
    inset-inline-end: 8px;
  }
</style>
