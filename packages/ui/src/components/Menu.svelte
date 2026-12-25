<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { tick } from 'svelte';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press } from '../motion/actions';
  import { motion } from '../motion/settings.svelte';
  import { computePosition, type Placement } from '../overlay/floating';
  import { overlayHistory } from '../overlay/history.svelte';
  import { support } from '../support';

  export interface MenuItem {
    id?: string;
    label: string;
    icon?: IconName;
    shortcut?: string;
    disabled?: boolean;
    /** Draw a divider before this item. */
    divider?: boolean;
    selected?: boolean;
    onselect?: () => void;
  }
  interface Props {
    open?: boolean;
    anchor?: HTMLElement | null;
    items: MenuItem[];
    placement?: Placement;
    label?: string;
    /** `auto` uses CSS anchor positioning when the browser has it, else the JS fallback. */
    positioning?: 'auto' | 'js';
    onclose?: () => void;
    class?: string;
  }
  let { open = $bindable(false), anchor, items, placement = 'bottom-start', label, positioning = 'auto', onclose, class: cls = '' }: Props = $props();

  let el: HTMLDivElement | undefined = $state();
  let pos = $state({ x: 0, y: 0, placement: 'bottom-start' as Placement });
  const nativePopover = $derived(support().popover);
  const useAnchor = $derived(positioning === 'auto' && support().anchorPositioning && nativePopover && !!anchor);
  const pid = $props.id();
  const aname = `--menu-${pid}`;
  /** Placement -> CSS `position-area` (logical start/end resolved against the anchor's direction). */
  function areaFor(pl: Placement, rtl: boolean): string {
    const [side, align] = pl.split('-') as [string, string | undefined];
    if (!align) return side;
    const span = (align === 'start') !== rtl ? 'span-right' : 'span-left';
    return `${side} ${span}`;
  }
  const area = $derived(useAnchor && anchor ? areaFor(placement, getComputedStyle(anchor).direction === 'rtl') : undefined);
  let shown = $state(false);
  let typed = '';
  let typedTimer: ReturnType<typeof setTimeout> | undefined;

  function place() {
    if (!el || !anchor || useAnchor) return;
    const a = anchor.getBoundingClientRect();
    const f = { width: el.offsetWidth, height: el.offsetHeight };
    pos = computePosition(a, f, placement, { width: innerWidth, height: innerHeight }, { rtl: getComputedStyle(anchor).direction === 'rtl' });
  }

  $effect(() => {
    if (!el) return;
    if (open && !shown) {
      shown = true;
      if (useAnchor && anchor) anchor.style.setProperty('anchor-name', aname);
      if (nativePopover) {
        try {
          el.showPopover();
        } catch {
          /* already open */
        }
      }
      tick().then(() => {
        place();
        if (!motion.reduced) {
          const fromTop = pos.placement.startsWith('top');
          el!.animate?.(
            [{ opacity: 0, scale: '0.9 0.6', transformOrigin: `${placement.endsWith('end') ? 'right' : 'left'} ${fromTop ? 'bottom' : 'top'}` }, { opacity: 1, scale: '1 1', transformOrigin: `${placement.endsWith('end') ? 'right' : 'left'} ${fromTop ? 'bottom' : 'top'}` }],
            { duration: motion.linear('fastSpatial').durationMs, easing: motion.linear('fastSpatial').easing },
          );
        }
        el!.querySelector<HTMLElement>('[role=menuitem]:not([aria-disabled=true])')?.focus();
      });
    } else if (!open && shown) {
      const done = () => {
        shown = false;
        if (nativePopover) {
          try {
            el!.hidePopover();
          } catch {
            /* closed */
          }
        }
        anchor?.style.removeProperty('anchor-name');
      };
      const a = motion.reduced ? null : el.animate?.([{ opacity: 1 }, { opacity: 0 }], { duration: 100, easing: 'ease-out', fill: 'forwards' });
      if (a) a.finished.then(done, done);
      else done();
    }
  });

  $effect(() => {
    if (!open) return;
    const onDoc = (e: PointerEvent) => {
      const t = e.target as Node;
      if (el?.contains(t) || anchor?.contains(t)) return;
      close(false);
    };
    const onResize = () => place();
    document.addEventListener('pointerdown', onDoc, true);
    addEventListener('resize', onResize);
    addEventListener('scroll', onResize, true);
    return () => {
      document.removeEventListener('pointerdown', onDoc, true);
      removeEventListener('resize', onResize);
      removeEventListener('scroll', onResize, true);
    };
  });

  function close(restore = true) {
    open = false;
    onclose?.();
    if (restore) anchor?.focus();
  }
  overlayHistory(() => open, () => close(false));
  function choose(it: MenuItem) {
    if (it.disabled) return;
    haptics.tick();
    close();
    it.onselect?.();
  }
  function key(e: KeyboardEvent) {
    const els = Array.from(el?.querySelectorAll<HTMLElement>('[role=menuitem]:not([aria-disabled=true])') ?? []);
    const i = els.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'Tab') {
      close(false);
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      els[(i + 1) % els.length]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      els[(i - 1 + els.length) % els.length]?.focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      els[0]?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      els[els.length - 1]?.focus();
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey) {
      typed += e.key.toLowerCase();
      clearTimeout(typedTimer);
      typedTimer = setTimeout(() => (typed = ''), 600);
      els.find((x) => x.textContent?.trim().toLowerCase().startsWith(typed))?.focus();
    }
  }
</script>

<div
  bind:this={el}
  class="menu {cls}"
  popover={nativePopover ? 'manual' : undefined}
  role="menu"
  aria-label={label ?? uiLabels.menu}
  tabindex="-1"
  data-open={shown || undefined}
  data-anchored={useAnchor || undefined}
  data-placement={pos.placement}
  style:--menu-anchor={useAnchor ? aname : undefined}
  style:position-area={area}
  style:left={useAnchor ? undefined : `${pos.x}px`}
  style:top={useAnchor ? undefined : `${pos.y}px`}
  onkeydown={key}
>
  {#each items as it, i (it.id ?? it.label + i)}
    {#if it.divider && i > 0}<hr class="hr" />{/if}
    <button
      type="button"
      role="menuitem"
      class="item sl"
      aria-disabled={it.disabled || undefined}
      data-selected={it.selected || undefined}
      onclick={() => choose(it)}
      use:press={{ haptic: false }}
    >
      <span class="ic">{#if it.icon}<Icon name={it.icon} size={24} />{/if}</span>
      <span class="lb">{it.label}</span>
      {#if it.selected}<Icon name="check" size={20} />{:else if it.shortcut}<span class="sc">{it.shortcut}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    inset: auto;
    margin: 0;
    z-index: 1500;
    min-width: 112px;
    max-width: min(320px, calc(100vw - 16px));
    padding: 8px;
    border: 0;
    border-radius: 20px;
    background: var(--md-sys-color-surface-container);
    color: var(--md-sys-color-on-surface);
    box-shadow: var(--md-sys-elevation-3);
    overflow: auto;
    max-height: calc(100dvh - 16px);
  }
  .menu:not([data-open]) {
    display: none;
  }
  .menu[data-anchored] {
    position-anchor: var(--menu-anchor);
    position-try-fallbacks: flip-block, flip-inline;
    margin-block: 4px;
    left: auto;
    top: auto;
  }
  .hr {
    border: 0;
    height: 1px;
    margin: 6px 4px;
    background: var(--md-sys-color-outline-variant);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 48px;
    padding: 8px 12px;
    border-radius: 12px;
    text-align: start;
    font-size: 16px;
    line-height: 24px;
    font-weight: 500;
    letter-spacing: 0.3px;
    color: var(--md-sys-color-on-surface);
    transition: border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .item:focus-visible {
    outline: none;
    background: color-mix(in srgb, var(--md-sys-color-on-surface) 10%, transparent);
    border-radius: 20px;
  }
  .item[data-selected] {
    background: var(--md-sys-color-tertiary-container);
    color: var(--md-sys-color-on-tertiary-container);
  }
  .item[aria-disabled='true'] {
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
    cursor: default;
  }
  .ic {
    display: grid;
    width: 24px;
    flex: none;
    color: var(--md-sys-color-on-surface-variant);
  }
  .ic:empty {
    display: none;
  }
  .lb {
    flex: 1;
  }
  .sc {
    display: inline-grid;
    place-items: center;
    min-inline-size: 22px;
    block-size: 22px;
    padding-inline: 6px;
    border: 1px solid var(--md-sys-color-outline-variant);
    border-block-end-width: 2px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    color: var(--md-sys-color-on-surface-variant);
  }
  @media (pointer: coarse) {
    .sc {
      display: none;
    }
  }
</style>
