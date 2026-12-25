<script lang="ts">
  import type { Snippet } from 'svelte';
  import { clamp } from '../util';

  interface Props {
    title: string;
    subtitle?: string;
    /** small and center stay one row; medium and large add a collapsing title block. */
    variant?: 'small' | 'center' | 'medium' | 'large';
    /** Scroll container. Defaults to the window. */
    scroller?: HTMLElement | null;
    navigation?: Snippet;
    actions?: Snippet;
    class?: string;
  }
  let { title, subtitle, variant = 'small', scroller = null, navigation, actions, class: cls = '' }: Props = $props();

  const tall = $derived(variant === 'medium' || variant === 'large');
  let block: HTMLElement | undefined = $state();
  let p = $state(0);
  let scrolled = $state(false);

  // Collapse progress follows the scroll (rAF-throttled). Only opacity/translate/weight change: no layout.
  $effect(() => {
    const target: HTMLElement | Window = scroller ?? window;
    let raf = 0;
    const read = () => {
      raf = 0;
      const y = scroller ? scroller.scrollTop : window.scrollY;
      const ref = Math.max(24, (block?.offsetHeight ?? 64) - 8);
      p = tall ? clamp(y / ref, 0, 1) : 0;
      scrolled = y > 2;
    };
    const on = () => {
      if (!raf) raf = requestAnimationFrame(read);
    };
    read();
    target.addEventListener('scroll', on, { passive: true });
    return () => {
      target.removeEventListener('scroll', on);
      cancelAnimationFrame(raf);
    };
  });
</script>

<div class="row {cls}" data-variant={variant} data-scrolled={scrolled || tall && p > 0.6 || undefined}>
  {#if navigation}<span class="nav">{@render navigation()}</span>{/if}
  <h1 class="t type-title-large" class:center={variant === 'center'} style:opacity={tall ? p : 1}>{title}</h1>
  {#if actions}<span class="act">{@render actions()}</span>{/if}
</div>
{#if tall}
  <div class="block" bind:this={block} data-variant={variant} style:--p={p}>
    <div class="big" style:opacity={1 - p * 1.3} style:translate="0 {-p * 16}px">
      <div class="bt" aria-hidden="true" style:font-weight={Math.round(800 - 300 * p)}>{title}</div>
      {#if subtitle}<p class="sub type-body-medium">{subtitle}</p>{/if}
    </div>
  </div>
{/if}

<style>
  .row {
    position: sticky;
    /* below the status bar / Dynamic Island when the app runs edge to edge (0 in a browser tab or a Home Screen app) */
    top: env(safe-area-inset-top, 0px);
    z-index: 20;
    display: flex;
    align-items: center;
    gap: 4px;
    min-height: 56px;
    padding-inline: 4px;
    background: var(--md-sys-color-surface);
    color: var(--md-sys-color-on-surface);
    transition: background-color var(--m3e-motion-default-effects-duration) var(--m3e-motion-default-effects-easing);
  }
  /* the large title is under this row: the row only carries the actions, so it is as short as a 48 px button */
  .row[data-variant='medium'],
  .row[data-variant='large'] {
    min-height: 48px;
  }
  .row[data-scrolled] {
    background: var(--md-sys-color-surface-container);
  }
  .nav,
  .act {
    display: inline-flex;
    align-items: center;
    flex: none;
  }
  .t {
    flex: 1;
    min-width: 0;
    margin: 0 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .t.center {
    text-align: center;
  }
  /* Tight large app bar: the title sits right under the 56 px action row (the status bar inset is added once, by the
     page, never again here). The block is as tall as its text, so Today's date line and a one line title both fit. */
  .block {
    display: flex;
    align-items: flex-end;
    padding: 0 16px 12px;
    background: var(--md-sys-color-surface);
  }
  .big {
    min-width: 0;
  }
  .bt {
    margin: 0;
    font-size: 28px;
    line-height: 36px;
    letter-spacing: -0.01em;
    overflow-wrap: anywhere;
  }
  .block[data-variant='large'] .bt {
    font-size: 40px;
    line-height: 44px;
  }
  .sub {
    margin: 4px 0 0;
    color: var(--md-sys-color-on-surface-variant);
  }
</style>
