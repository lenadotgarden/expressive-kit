<script lang="ts">
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';
  import Badge from './Badge.svelte';

  export interface TabItem {
    id: string;
    label: string;
    icon?: IconName;
    badge?: number | string;
    disabled?: boolean;
  }
  interface Props {
    items: TabItem[];
    value?: string;
    variant?: 'primary' | 'secondary';
    label: string;
    /** Element ids of the panels follow `${idPrefix}-panel-${id}`; tabs get `${idPrefix}-tab-${id}`. */
    idPrefix?: string;
    /** Set when matching `${idPrefix}-panel-${id}` elements exist (adds aria-controls). */
    panels?: boolean;
    onchange?: (id: string) => void;
    class?: string;
  }
  let { items, value = $bindable(), variant = 'primary', label, idPrefix = 'tabs', panels = false, onchange, class: cls = '' }: Props = $props();

  let list: HTMLDivElement | undefined = $state();
  let ind = $state({ x: 0, w: 0, ready: false });
  const current = $derived(value ?? items[0]?.id);

  function measure() {
    const el = list?.querySelector<HTMLElement>('[aria-selected=true]');
    if (!el || !list) return;
    const inner = el.querySelector<HTMLElement>('.tl');
    const w = variant === 'primary' && inner ? inner.offsetWidth + 8 : el.offsetWidth;
    const x = variant === 'primary' && inner ? el.offsetLeft + inner.offsetLeft - 4 : el.offsetLeft;
    ind = { x, w, ready: true };
  }
  $effect(() => {
    void current;
    void items;
    void variant;
    queueMicrotask(measure);
  });
  $effect(() => {
    if (!list || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(list);
    document.fonts?.ready.then(measure);
    return () => ro.disconnect();
  });
  function select(id: string) {
    value = id;
    onchange?.(id);
  }
  function key(e: KeyboardEvent) {
    const enabled = items.filter((i) => !i.disabled);
    const i = enabled.findIndex((t) => t.id === current);
    const rtl = list ? getComputedStyle(list).direction === 'rtl' : false;
    let n = -1;
    if (e.key === (rtl ? 'ArrowLeft' : 'ArrowRight')) n = (i + 1) % enabled.length;
    else if (e.key === (rtl ? 'ArrowRight' : 'ArrowLeft')) n = (i - 1 + enabled.length) % enabled.length;
    else if (e.key === 'Home') n = 0;
    else if (e.key === 'End') n = enabled.length - 1;
    if (n < 0) return;
    e.preventDefault();
    const t = enabled[n]!;
    select(t.id);
    list?.querySelector<HTMLElement>(`#${idPrefix}-tab-${t.id}`)?.focus();
  }
</script>

<div class="tabs {cls}" data-variant={variant}>
  <div class="list" role="tablist" aria-label={label} bind:this={list} onkeydown={key} tabindex="-1">
    {#each items as t (t.id)}
      <button
        id="{idPrefix}-tab-{t.id}"
        class="tab sl"
        role="tab"
        type="button"
        aria-selected={t.id === current}
        aria-controls={panels ? `${idPrefix}-panel-${t.id}` : undefined}
        tabindex={t.id === current ? 0 : -1}
        disabled={t.disabled}
        onclick={() => select(t.id)}
        use:press={{ haptic: 'tick' }}
        use:ripple
      >
        <span class="tl">
          {#if t.icon}<Icon name={t.icon} size={24} fill={t.id === current} />{/if}
          <span class="txt">{t.label}</span>
          {#if t.badge !== undefined}<Badge value={t.badge} tone="primary" />{/if}
        </span>
      </button>
    {/each}
    <span class="ind" class:ready={ind.ready} style:--x="{ind.x}px" style:--w="{ind.w}px" aria-hidden="true"></span>
  </div>
</div>

<style>
  .tabs {
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
    min-width: 0;
  }
  .list {
    position: relative;
    display: flex;
    overflow-x: auto;
    overflow-y: hidden;
    overscroll-behavior: contain;
    touch-action: pan-x;
    scrollbar-width: none;
  }
  .list::-webkit-scrollbar {
    display: none;
  }
  .tab {
    flex: 1 0 auto;
    display: grid;
    place-items: center;
    min-height: 48px;
    padding-inline: 16px;
    color: var(--md-sys-color-on-surface-variant);
    font-size: 14px;
    line-height: 20px;
    font-weight: 600;
    letter-spacing: 0.1px;
    transition: color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .tl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    position: relative;
    z-index: 1;
  }
  .tab[aria-selected='true'] {
    color: var(--md-sys-color-primary);
  }
  .tab:disabled {
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
  }
  [data-variant='primary'] .tab {
    min-height: 64px;
  }
  [data-variant='primary'] .tl {
    flex-direction: column;
    gap: 2px;
  }
  .ind {
    position: absolute;
    bottom: 0;
    left: 0;
    height: 3px;
    width: var(--w);
    translate: var(--x) 0;
    border-radius: 3px 3px 0 0;
    background: var(--md-sys-color-primary);
    pointer-events: none;
  }
  .ind.ready {
    transition:
      translate var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing),
      width var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing);
  }
  [data-variant='primary'] .ind {
    height: 4px;
    border-radius: 4px 4px 0 0;
  }
  :global([dir='rtl']) .ind {
    left: auto;
    right: 0;
    translate: calc(var(--x) * -1) 0;
  }
</style>
