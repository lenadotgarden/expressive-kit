<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import type { Snippet } from 'svelte';
  import { motion } from '../motion/settings.svelte';
  import { animateSpring } from '../motion/waapi';
  import { overlayHistory } from '../overlay/history.svelte';
  import { fadeBackdrop, hideDialog, showDialog } from '../overlay/modal';
  import Icon from '../icons/Icon.svelte';
  import IconButton from './IconButton.svelte';

  interface Props {
    open?: boolean;
    value?: string;
    placeholder?: string;
    label?: string;
    /** The SearchBar that opened it: the view grows out of this element's box (container transform). */
    origin?: HTMLElement | null;
    onsubmit?: (v: string) => void;
    onclose?: () => void;
    children?: Snippet;
    class?: string;
  }
  let { open = $bindable(false), value = $bindable(''), placeholder, label, origin = null, onsubmit, onclose, children, class: cls = '' }: Props = $props();
  let el: HTMLDialogElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();

  function inset(r: DOMRect): string {
    const w = innerWidth;
    const h = innerHeight;
    return `inset(${Math.max(0, r.top)}px ${Math.max(0, w - r.right)}px ${Math.max(0, h - r.bottom)}px ${Math.max(0, r.left)}px round 28px)`;
  }
  $effect(() => {
    if (!el) return;
    if (open && !el.open) {
      showDialog(el);
      fadeBackdrop(el, 0, 1, 180);
      const r = origin?.getBoundingClientRect();
      if (r) animateSpring(el, [{ clipPath: inset(r) }, { clipPath: 'inset(0px 0px 0px 0px round 0px)' }], 'defaultSpatial', { flourish: false });
      else animateSpring(el, [{ opacity: 0 }, { opacity: 1 }], 'defaultEffects');
      input?.focus();
    } else if (!open && el.open) {
      const r = origin?.getBoundingClientRect();
      hideDialog(el, () =>
        r && !motion.reduced
          ? (el!.animate?.([{ clipPath: 'inset(0px 0px 0px 0px round 0px)' }, { clipPath: inset(r) }], { duration: 220, easing: 'cubic-bezier(.3,0,.8,.15)', fill: 'forwards' }) ?? null)
          : (el!.animate?.([{ opacity: 1 }, { opacity: 0 }], { duration: 120, fill: 'forwards' }) ?? null),
      );
    }
  });
  function close() {
    open = false;
    onclose?.();
  }
  overlayHistory(() => open, () => close());
</script>

<dialog bind:this={el} class="kit-dialog sv {cls}" aria-label={label ?? uiLabels.search} oncancel={(e) => { e.preventDefault(); close(); }} onclose={() => open && close()}>
  <div class="panel">
    <div class="bar" role="search">
      <IconButton icon="arrow_back" label={uiLabels.closeSearch} onclick={close} />
      <input
        bind:this={input}
        type="search"
        bind:value
        {placeholder}
        aria-label={label ?? uiLabels.search}
        enterkeyhint="search"
        onkeydown={(e) => e.key === 'Enter' && onsubmit?.(value)}
      />
      {#if value}<IconButton icon="close" label={uiLabels.clear} onclick={() => { value = ''; input?.focus(); }} />{:else}<span class="end"><Icon name="search" /></span>{/if}
    </div>
    <div class="results">{@render children?.()}</div>
  </div>
</dialog>

<style>
  .sv {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    background: var(--md-sys-color-surface-container-high);
  }
  .panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    max-width: 720px;
    margin-inline: auto;
  }
  .bar {
    padding-top: env(safe-area-inset-top, 0px);
    display: flex;
    align-items: center;
    gap: 4px;
    min-height: 72px;
    padding-inline: 8px 12px;
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }
  input {
    flex: 1;
    min-width: 0;
    height: 56px;
    border: 0;
    outline: 0;
    background: transparent;
    font-size: 18px;
    letter-spacing: 0.3px;
    color: var(--md-sys-color-on-surface);
  }
  input::-webkit-search-cancel-button {
    display: none;
  }
  .end {
    display: grid;
    place-items: center;
    width: 48px;
    color: var(--md-sys-color-on-surface-variant);
  }
  .results {
    flex: 1;
    overflow: auto;
    padding: 8px;
  }
</style>
