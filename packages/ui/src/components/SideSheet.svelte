<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';
  import { animateSpring } from '../motion/waapi';
  import { motion } from '../motion/settings.svelte';
  import { overlayHistory } from '../overlay/history.svelte';
  import { fadeBackdrop, hideDialog, showDialog } from '../overlay/modal';
import { uiLabels } from '../labels.svelte';
  import IconButton from './IconButton.svelte';

  interface Props {
    open?: boolean;
    title: string;
    /** Edge it slides in from (logical: end = right in LTR). */
    side?: 'end' | 'start';
    /** Accessible name of the close button. */
    closeLabel?: string;
    onclose?: () => void;
    actions?: Snippet;
    children: Snippet;
    class?: string;
  }
  let { open = $bindable(false), title, side = 'end', closeLabel, onclose, actions, children, class: cls = '' }: Props = $props();
  let el: HTMLDialogElement | undefined = $state();
  const id = $props.id();
  const dirSign = () => (getComputedStyle(el!).direction === 'rtl' ? -1 : 1) * (side === 'end' ? 1 : -1);

  $effect(() => {
    if (!el) return;
    if (open && !el.open) {
      showDialog(el);
      haptics.tick();
      fadeBackdrop(el, 0, 1, 250);
      animateSpring(el.querySelector('.panel')!, [{ translate: `${dirSign() * 100}% 0` }, { translate: '0 0' }], 'defaultSpatial');
    } else if (!open && el.open) {
      fadeBackdrop(el, 1, 0, 150);
      const panel = el.querySelector('.panel')!;
      hideDialog(el, () => panel.animate?.([{ translate: '0 0' }, { translate: `${dirSign() * 100}% 0` }], { duration: Math.min(260, motion.linear('fastSpatial').durationMs), easing: 'cubic-bezier(.3,0,.8,.15)', fill: 'forwards' }) ?? null);
    }
  });
  function request() {
    open = false;
    onclose?.();
  }
  overlayHistory(() => open, () => request());
</script>

<dialog
  bind:this={el}
  class="kit-dialog side {cls}"
  data-side={side}
  aria-labelledby="{id}-t"
  oncancel={(e) => {
    e.preventDefault();
    request();
  }}
  onclose={() => {
    if (open) request();
  }}
  onclick={(e) => {
    if (e.target === el) request();
  }}
>
  <div class="panel">
    <header>
      <!-- svelte-ignore a11y_autofocus (a modal moves focus to its title so screen readers start there) -->
      <h2 id="{id}-t" tabindex="-1" autofocus>{title}</h2>
      <IconButton icon="close" label={closeLabel ?? uiLabels.close} onclick={request} />
    </header>
    <div class="content">{@render children()}</div>
    {#if actions}<footer>{@render actions()}</footer>{/if}
  </div>
</dialog>

<style>
  .side {
    position: fixed;
    inset: 0;
    width: 100%;
    height: 100%;
    background: transparent;
    display: none;
  }
  .side[open] {
    display: block;
  }
  .panel {
    position: absolute;
    inset-block: 0;
    inset-inline-end: 0;
    display: flex;
    flex-direction: column;
    width: min(400px, calc(100vw - 56px));
    border-radius: 28px 0 0 28px;
    background: var(--md-sys-color-surface-container-low);
    box-shadow: var(--md-sys-elevation-3);
  }
  [data-side='start'] .panel {
    inset-inline-end: auto;
    inset-inline-start: 0;
    border-radius: 0 28px 28px 0;
  }
  :global([dir='rtl']) .panel {
    border-radius: 0 28px 28px 0;
  }
  :global([dir='rtl']) [data-side='start'] .panel {
    border-radius: 28px 0 0 28px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 16px 12px 8px 24px;
  }
  h2 {
    outline: none;
    margin: 0;
    font-size: 24px;
    line-height: 32px;
    font-weight: 500;
  }
  .content {
    flex: 1;
    overflow: auto;
    padding: 8px 24px 24px;
  }
  footer {
    display: flex;
    gap: 8px;
    justify-content: flex-end;
    padding: 16px 24px;
    border-top: 1px solid var(--md-sys-color-outline-variant);
  }
</style>
