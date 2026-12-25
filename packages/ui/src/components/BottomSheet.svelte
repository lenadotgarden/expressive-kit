<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';
import { uiLabels } from '../labels.svelte';
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator } from '../motion/spring';
  import { overlayHistory } from '../overlay/history.svelte';
  import { fadeBackdrop, hideDialog, showDialog } from '../overlay/modal';
  import { clamp, rubber } from '../util';

  interface Props {
    open?: boolean;
    title: string;
    /** Resting heights as fractions of the viewport, ascending. */
    snaps?: number[];
    /** Size the sheet to its content (up to the largest snap) instead of a fixed share of the screen. */
    fit?: boolean;
    /** Index into `snaps` (bindable). */
    snap?: number;
    dismissible?: boolean;
    /** Accessible name of the drag handle (the app passes a translated one). */
    handleLabel?: string;
    modal?: boolean;
    onclose?: () => void;
    children: Snippet;
    class?: string;
  }
  let { open = $bindable(false), title, snaps = [0.45, 0.9], fit = false, snap = $bindable(0), dismissible = true, handleLabel, modal = true, onclose, children, class: cls = '' }: Props = $props();

  let el: HTMLDialogElement | undefined = $state();
  let vh = $state(typeof innerHeight === 'number' ? innerHeight : 800);
  let ty = $state(10000);
  let dragging = $state(false);
  const id = $props.id();
  // `fit`: the panel is as tall as its content (handle 48 + title 28 + content padding 36), never taller than the largest snap
  let innerH = $state(0);
  const base = $derived(Math.round(Math.max(...snaps) * vh));
  const maxH = $derived(fit && innerH > 0 ? Math.min(base, 48 + 28 + 36 + innerH + 4) : base);
  const pos = (i: number) => (fit ? 0 : maxH - Math.round((snaps[clamp(i, 0, snaps.length - 1)] ?? 0.5) * vh));
  const anim = new SpringAnimator(motion.spring('defaultSpatial'), 10000, (v) => {
    ty = v;
  });
  let y0 = 0;
  let t0 = 0;
  let samples: Array<[number, number]> = [];

  function settle(target: number, v = 0) {
    anim.setSpec(motion.spring('defaultSpatial'));
    if (motion.reduced) anim.snap(target);
    else anim.to(target, v);
  }

  $effect(() => {
    if (!el) return;
    vh = innerHeight;
    if (open && !el.open) {
      showDialog(el, modal);
      haptics.tick();
      fadeBackdrop(el, 0, 1, 250);
      anim.snap(maxH + 8);
      requestAnimationFrame(() => settle(pos(snap)));
    } else if (!open && el.open) {
      fadeBackdrop(el, 1, 0, 150);
      anim.setSpec(motion.spring('fastSpatial'));
      if (motion.reduced) anim.snap(maxH + 8);
      else anim.to(maxH + 8);
      const wait = motion.reduced ? 0 : 220;
      setTimeout(() => hideDialog(el!), wait);
    }
  });
  $effect(() => {
    const on = () => {
      vh = innerHeight;
      if (open) anim.snap(pos(snap));
    };
    addEventListener('resize', on);
    return () => removeEventListener('resize', on);
  });
  $effect(() => () => anim.stop());

  function request() {
    open = false;
    onclose?.();
  }
  // a non-modal sheet is a persistent panel, not something back should dismiss
  overlayHistory(() => open && modal, () => request());
  function down(e: PointerEvent) {
    dragging = true;
    anim.stop();
    y0 = e.clientY - ty;
    t0 = performance.now();
    samples = [[t0, ty]];
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!dragging) return;
    let next = e.clientY - y0;
    if (next < 0) next = -rubber(-next, 120, 0.5);
    ty = next;
    const now = performance.now();
    samples.push([now, ty]);
    samples = samples.filter(([t]) => now - t < 120);
  }
  function up() {
    if (!dragging) return;
    dragging = false;
    const a = samples[0];
    const b = samples[samples.length - 1];
    const v = a && b && b[0] > a[0] ? ((b[1] - a[1]) / (b[0] - a[0])) * 1000 : 0;
    const projected = ty + v * 0.18;
    const targets = snaps.map((_, i) => pos(i));
    if (dismissible) targets.push(maxH + 8);
    let best = 0;
    targets.forEach((t, i) => {
      if (Math.abs(t - projected) < Math.abs(targets[best]! - projected)) best = i;
    });
    if (best < snaps.length) {
      if (best !== snap) haptics.tick();
      snap = best;
      settle(targets[best]!, v);
    } else {
      request();
    }
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      snap = Math.min(snaps.length - 1, snap + 1);
      haptics.tick();
      settle(pos(snap));
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (snap === 0 && dismissible) request();
      else {
        snap = Math.max(0, snap - 1);
        haptics.tick();
        settle(pos(snap));
      }
    }
  }
</script>

<dialog
  bind:this={el}
  class="kit-dialog sheet {cls}"
  class:nonmodal={!modal}
  aria-labelledby="{id}-t"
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
  <div class="panel" style:height="{maxH}px" style:translate="0 {ty}px" data-dragging={dragging || undefined}>
    <div
      class="handle-area"
      role="button"
      tabindex="0"
      aria-label={handleLabel ?? uiLabels.sheetHandle}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
      onkeydown={key}
    >
      <span class="handle"></span>
    </div>
    <!-- svelte-ignore a11y_autofocus (a modal moves focus to its title so screen readers start there) -->
    <h2 id="{id}-t" class="title" tabindex="-1" autofocus>{title}</h2>
    <div class="content" tabindex="-1"><div class="inner" bind:offsetHeight={innerH}>{@render children()}</div></div>
  </div>
</dialog>

<style>
  .sheet {
    position: fixed;
    inset: auto 0 0 0;
    width: 100%;
    height: auto;
    margin: 0;
    background: transparent;
    display: none;
  }
  .sheet[open] {
    display: block;
  }
  .panel {
    display: flex;
    flex-direction: column;
    width: min(100%, 640px);
    margin-inline: auto;
    border-radius: 28px 28px 0 0;
    background: var(--md-sys-color-surface-container-low);
    box-shadow: var(--md-sys-elevation-1);
    will-change: translate;
    touch-action: none;
  }
  .handle-area {
    display: grid;
    place-items: center;
    height: 48px;
    flex: none;
    cursor: grab;
    touch-action: none;
    border-radius: 28px 28px 0 0;
  }
  .panel[data-dragging] .handle-area {
    cursor: grabbing;
  }
  .handle-area:focus-visible {
    outline-offset: -6px;
  }
  .handle {
    width: 32px;
    height: 4px;
    border-radius: 2px;
    background: var(--md-sys-color-on-surface-variant);
    opacity: 0.5;
    transition: width var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .panel[data-dragging] .handle,
  .handle-area:hover .handle {
    width: 48px;
    opacity: 0.8;
  }
  .title {
    margin: 0;
    outline: none;
    padding-inline: 24px;
    font-size: 22px;
    line-height: 28px;
    font-weight: 500;
  }
  .inner {
    display: flow-root;
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 24px calc(24px + env(safe-area-inset-bottom, 0px));
    touch-action: pan-y;
    overscroll-behavior: contain;
  }
  .nonmodal {
    pointer-events: none;
  }
  .nonmodal .panel {
    pointer-events: auto;
  }
</style>
