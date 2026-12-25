<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { tick } from 'svelte';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';

  export interface FabMenuItem {
    icon: IconName;
    label: string;
    onselect?: () => void;
  }
  interface Props {
    items: FabMenuItem[];
    open?: boolean;
    /** Toggle FAB icon (becomes `close` when open). */
    icon?: IconName;
    label?: string;
    class?: string;
  }
  let { items, open = $bindable(false), icon = 'add', label, class: cls = '' }: Props = $props();

  let root: HTMLDivElement | undefined = $state();
  let toggleEl: HTMLButtonElement | undefined = $state();
  const menuId = $props.id();

  async function setOpen(v: boolean) {
    open = v;
    haptics.tick();
    if (v) {
      await tick();
      root?.querySelector<HTMLElement>('[role=menuitem]')?.focus();
    }
  }
  function onKey(e: KeyboardEvent) {
    if (!open) return;
    const els = Array.from(root?.querySelectorAll<HTMLElement>('[role=menuitem]') ?? []);
    const i = els.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      open = false;
      toggleEl?.focus();
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const n = e.key === 'ArrowUp' ? (i <= 0 ? els.length - 1 : i - 1) : (i + 1) % els.length;
      els[n]?.focus();
    }
  }
  $effect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (root && !root.contains(e.target as Node)) open = false;
    };
    document.addEventListener('pointerdown', away);
    return () => document.removeEventListener('pointerdown', away);
  });
</script>

<div class="fm {cls}" bind:this={root} onkeydown={onKey} role="presentation" data-open={open}>
  <ul id={menuId} class="items" role="menu" aria-label={label} inert={!open}>
    {#each items as it, i (it.label)}
      <li style:--i={items.length - 1 - i} role="none">
        <button
          class="item sl hit"
          role="menuitem"
          tabindex={open ? 0 : -1}
          onclick={() => {
            haptics.confirm();
            open = false;
            it.onselect?.();
            toggleEl?.focus();
          }}
          use:press
          use:ripple
        >
          <Icon name={it.icon} /><span>{it.label}</span>
        </button>
      </li>
    {/each}
  </ul>
  <button
    bind:this={toggleEl}
    class="toggle sl hit"
    aria-label={label ?? uiLabels.actions}
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={menuId}
    onclick={() => setOpen(!open)}
    use:press
    use:ripple={{ centered: true }}
  >
    <span class="stack"><Icon name={icon} class="i-open" /><Icon name="close" class="i-close" /></span>
  </button>
</div>

<style>
  .fm {
    position: relative;
    display: inline-flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 16px;
  }
  .items {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    pointer-events: none;
  }
  .fm[data-open='true'] .items {
    pointer-events: auto;
  }
  li {
    display: block;
    opacity: 0;
    translate: 0 24px;
    scale: 0.7;
    transform-origin: right bottom;
    transition:
      translate var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing) calc(var(--i) * 25ms),
      scale var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing) calc(var(--i) * 25ms),
      opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing) calc(var(--i) * 25ms);
  }
  .fm[data-open='true'] li {
    opacity: 1;
    translate: 0 0;
    scale: 1;
  }
  .item {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    height: 56px;
    padding-inline: 20px 24px;
    border-radius: 28px;
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
    font-size: 16px;
    font-weight: 600;
    box-shadow: var(--md-sys-elevation-2);
    white-space: nowrap;
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .item:is(:global([data-pressed]), :active) {
    scale: 0.96;
  }
  .toggle {
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    border-radius: 16px;
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
    box-shadow: var(--md-sys-elevation-3);
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .fm[data-open='true'] .toggle {
    border-radius: 28px;
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
  }
  .stack {
    display: grid;
    place-items: center;
  }
  .stack > :global(*) {
    grid-area: 1 / 1;
    transition:
      rotate var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .stack > :global(.i-close) {
    opacity: 0;
    rotate: -90deg;
    scale: 0.6;
  }
  .fm[data-open='true'] .stack > :global(.i-close) {
    opacity: 1;
    rotate: 0deg;
    scale: 1;
  }
  .fm[data-open='true'] .stack > :global(.i-open) {
    opacity: 0;
    rotate: 90deg;
    scale: 0.6;
  }
</style>
