<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { animateSpring } from '../motion/waapi';
  import { motion } from '../motion/settings.svelte';
  import IconButton from './IconButton.svelte';
  import { overlayHistory } from '../overlay/history.svelte';
  import { fadeBackdrop, hideDialog, showDialog } from '../overlay/modal';

  interface Props {
    open?: boolean;
    title: string;
    icon?: IconName;
    /** Backdrop click and Escape close it. Set false for blocking choices. */
    dismissible?: boolean;
    fullscreen?: boolean;
    /** Max width in px for the centred (non-fullscreen) dialog. */
    width?: number;
    /** When given, a close button with this accessible name is drawn in the header. */
    closeLabel?: string;
    onclose?: () => void;
    actions?: Snippet;
    children: Snippet;
    class?: string;
  }
  let { open = $bindable(false), title, icon, dismissible = true, fullscreen = false, width = 560, closeLabel, onclose, actions, children, class: cls = '' }: Props = $props();
  let el: HTMLDialogElement | undefined = $state();
  const id = $props.id();

  $effect(() => {
    if (!el) return;
    if (open && !el.open) {
      showDialog(el);
      haptics.tick();
      fadeBackdrop(el, 0, 1);
      animateSpring(el, [{ opacity: 0, scale: fullscreen ? '1 1' : '0.86', translate: fullscreen ? '0 40px' : '0 0' }, { opacity: 1, scale: '1', translate: '0 0' }], 'defaultSpatial', { flourish: false });
    } else if (!open && el.open) {
      fadeBackdrop(el, 1, 0, 120);
      hideDialog(el, () => el!.animate?.([{ opacity: 1, scale: '1' }, { opacity: 0, scale: fullscreen ? '1' : '0.94' }], { duration: Math.min(150, motion.linear('fastEffects').durationMs + 20), easing: 'ease-in', fill: 'forwards' }) ?? null);
    }
  });
  /** A body that scrolls must be reachable from the keyboard (axe: scrollable-region-focusable). */
  function scrollFocusable(node: HTMLElement) {
    const sync = () => (node.scrollHeight > node.clientHeight + 1 ? node.setAttribute('tabindex', '0') : node.removeAttribute('tabindex'));
    const ro = new ResizeObserver(sync);
    ro.observe(node);
    for (const c of node.children) ro.observe(c);
    sync();
    return { destroy: () => ro.disconnect() };
  }
  function request() {
    open = false;
    onclose?.();
  }
  overlayHistory(() => open, () => request());
</script>

<dialog
  bind:this={el}
  class="kit-dialog dlg {cls}"
  class:fullscreen
  style:--dlg-w="{width}px"
  aria-labelledby="{id}-t"
  aria-describedby="{id}-b"
  oncancel={(e) => {
    e.preventDefault();
    if (dismissible) request();
  }}
  onclose={() => {
    if (open) request();
  }}
  onclick={(e) => {
    if (dismissible && e.target === el) request();
  }}
>
  <div class="panel">
    {#if icon}<span class="ic"><Icon name={icon} size={24} /></span>{/if}
    <div class="head">
      <h2 id="{id}-t" class="title" class:center={!!icon}>{title}</h2>
      {#if closeLabel}<IconButton icon="close" label={closeLabel} onclick={request} class="x" />{/if}
    </div>
    <div id="{id}-b" class="body" use:scrollFocusable>{@render children()}</div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </div>
</dialog>

<style>
  .dlg {
    width: min(var(--dlg-w, 560px), calc(100vw - 32px));
    max-height: calc(100dvh - 48px);
    background: transparent;
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 16px;
    max-height: calc(100dvh - 48px);
    padding: 24px;
    border-radius: 28px;
    background: var(--md-sys-color-surface-container-high);
    box-shadow: var(--md-sys-elevation-3);
  }
  .fullscreen {
    width: 100vw;
    height: 100dvh;
    max-height: 100dvh;
  }
  .fullscreen .panel {
    height: 100%;
    max-height: 100%;
    padding-top: calc(24px + env(safe-area-inset-top, 0px));
    padding-bottom: calc(24px + env(safe-area-inset-bottom, 0px));
    border-radius: 0;
  }
  .ic {
    align-self: center;
    color: var(--md-sys-color-secondary);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .head :global(.x) {
    margin-inline-end: -8px;
  }
  .title {
    margin: 0;
    flex: 1;
    font-size: 24px;
    line-height: 32px;
    font-weight: 500;
  }
  .title.center {
    text-align: center;
  }
  .body {
    overflow: auto;
    font-size: 14px;
    line-height: 20px;
    letter-spacing: 0.25px;
    color: var(--md-sys-color-on-surface-variant);
    min-height: 0;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
