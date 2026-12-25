<script lang="ts" module>
  import type { IconName } from '../icons/names';
  export interface SwipeRowAction {
    icon: IconName;
    /** Accessible name; the Alt+Arrow keyboard equivalent triggers the same action. */
    label: string;
    tone?: 'primary' | 'secondary' | 'tertiary';
    onaction: () => void;
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator } from '../motion/spring';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';
  import { clamp, rubber } from '../util';

  interface Props {
    /** Revealed when swiping toward the end (right in LTR). */
    startAction?: SwipeRowAction;
    /** Revealed when swiping toward the start (left in LTR). */
    endAction?: SwipeRowAction;
    /** Pixels the row must travel before the action fires on release. */
    threshold?: number;
    disabled?: boolean;
    class?: string;
    children: Snippet;
  }
  let { startAction, endAction, threshold = 96, disabled = false, class: cls = '', children }: Props = $props();

  const swipeable = $derived(!disabled && (!!startAction || !!endAction));
  let dx = $state(0);
  let dragging = $state(false);
  let crossed = $state(false);
  let root: HTMLElement | undefined = $state();
  let x0 = 0;
  let y0 = 0;
  let started = false;
  let moved = false;
  let samples: Array<[number, number]> = [];
  const anim = new SpringAnimator(motion.spring('defaultSpatial'), 0, (v) => {
    dx = v;
  });
  $effect(() => () => anim.stop());

  const dir = () => (root && getComputedStyle(root).direction === 'rtl' ? -1 : 1);
  function down(e: PointerEvent) {
    if (!swipeable || e.button > 0) return;
    x0 = e.clientX;
    y0 = e.clientY;
    started = true;
    moved = false;
    samples = [[performance.now(), 0]];
    anim.stop();
  }
  function move(e: PointerEvent) {
    if (!started) return;
    const ddx = e.clientX - x0;
    const ddy = e.clientY - y0;
    if (!dragging) {
      if (Math.abs(ddx) > 12 && Math.abs(ddx) > Math.abs(ddy) * 1.5) {
        dragging = true;
        moved = true;
        root?.setPointerCapture(e.pointerId);
      } else if (Math.abs(ddy) > 10) {
        started = false;
        return;
      } else return;
    }
    const w = root?.clientWidth ?? 360;
    const logical = ddx * dir();
    const allowed = logical > 0 ? !!startAction : !!endAction;
    const sign = Math.sign(logical);
    const eased = allowed
      ? sign * Math.min(Math.abs(logical), threshold) + sign * rubber(Math.max(0, Math.abs(logical) - threshold), w * 0.4)
      : sign * rubber(Math.abs(logical), 72, 0.4);
    dx = eased;
    const was = crossed;
    crossed = allowed && Math.abs(eased) >= threshold - 1;
    if (crossed && !was) haptics.tick();
    if (!crossed && was) haptics.tick();
    const now = performance.now();
    samples.push([now, dx]);
    samples = samples.filter(([t]) => now - t < 100);
  }
  function up() {
    if (!started) return;
    started = false;
    if (!dragging) return;
    dragging = false;
    const first = samples[0];
    const last = samples[samples.length - 1];
    const v = first && last && last[0] > first[0] ? ((last[1] - first[1]) / (last[0] - first[0])) * 1000 : 0;
    const fire = crossed ? (dx > 0 ? startAction : endAction) : undefined;
    crossed = false;
    anim.setSpec(motion.spring('defaultSpatial'));
    if (motion.reduced) anim.snap(0);
    else anim.to(0, v);
    if (fire) {
      haptics.success();
      fire.onaction();
    }
  }
  /** A drag must not turn into a click on whatever the finger lifted over. */
  function clickCapture(e: MouseEvent) {
    if (moved) {
      e.preventDefault();
      e.stopPropagation();
      moved = false;
    }
  }
  function key(e: KeyboardEvent) {
    if (!e.altKey || !swipeable) return;
    const toward = (e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0) * dir();
    const act = toward > 0 ? startAction : toward < 0 ? endAction : undefined;
    if (act) {
      e.preventDefault();
      haptics.success();
      act.onaction();
    }
  }
  const revealed = $derived(dx > 0 ? startAction : dx < 0 ? endAction : undefined);
  const mag = $derived(Math.abs(dx));
</script>

<div
  class="sw {cls}"
  data-swipe={swipeable || undefined}
  data-dragging={dragging || undefined}
  bind:this={root}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onclickcapture={clickCapture}
  onkeydown={key}
  role="presentation"
>
  {#if swipeable}
    <div class="reveal" aria-hidden="true" data-side={dx > 0 ? 'start' : dx < 0 ? 'end' : 'none'} data-tone={revealed?.tone ?? 'secondary'} data-crossed={crossed || undefined}>
      {#if revealed}
        <span class="rv" style:inline-size="{mag}px">
          <span class="pop" style:scale={clamp(0.5 + mag / threshold / 2, 0.5, 1) * (crossed ? 1.18 : 1)} style:opacity={clamp(mag / 36, 0, 1)}>
            <ShapeMorph from="Circle" to="Cookie9Sided" morphed={crossed} size={44}>
              <Icon name={revealed.icon} size={22} fill={crossed} />
            </ShapeMorph>
          </span>
          <span class="rl" style:opacity={clamp((mag - 30) / 40, 0, 1)}>{revealed.label}</span>
        </span>
      {/if}
    </div>
  {/if}
  <div class="face" style:translate={dx ? `${dx}px 0` : undefined}>
    {@render children()}
  </div>
</div>

<style>
  .sw {
    position: relative;
    border-radius: var(--sw-radius, 28px);
    overflow: clip;
    touch-action: pan-y;
  }
  .face {
    position: relative;
    border-radius: inherit;
    will-change: translate;
  }
  .sw[data-dragging] {
    cursor: grabbing;
    user-select: none;
  }
  .reveal {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    padding-inline: 22px;
    background: var(--md-sys-color-secondary-container);
    color: var(--md-sys-color-on-secondary-container);
    transition: background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .reveal[data-tone='primary'] {
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
  }
  .reveal[data-tone='tertiary'] {
    background: var(--md-sys-color-tertiary-container);
    color: var(--md-sys-color-on-tertiary-container);
  }
  .reveal[data-side='end'] .rv {
    inset-inline-start: auto;
    inset-inline-end: 0;
  }
  .rv {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 2px;
    overflow: clip;
    padding-inline: 4px;
  }
  .rl {
    max-inline-size: 100%;
    font-size: 14px;
    line-height: 16px;
    font-weight: 700;
    text-align: center;
    text-wrap: balance;
    overflow-wrap: normal;
    hyphens: manual;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
  /* threshold crossed: the field floods with the solid tone, so the pop is seen as well as felt */
  .reveal[data-crossed][data-tone='secondary'] {
    background: var(--md-sys-color-secondary);
    color: var(--md-sys-color-on-secondary);
  }
  .reveal[data-crossed][data-tone='tertiary'] {
    background: var(--md-sys-color-tertiary);
    color: var(--md-sys-color-on-tertiary);
  }
  .reveal[data-crossed][data-tone='primary'] {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
  }

  .reveal[data-side='none'] {
    visibility: hidden;
  }
  .pop {
    display: grid;
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .reveal[data-tone='secondary'] {
    --sw-shape: var(--md-sys-color-secondary);
    --sw-glyph: var(--md-sys-color-on-secondary);
  }
  .reveal[data-tone='tertiary'] {
    --sw-shape: var(--md-sys-color-tertiary);
    --sw-glyph: var(--md-sys-color-on-tertiary);
  }
  .reveal[data-tone='primary'] {
    --sw-shape: var(--md-sys-color-primary);
    --sw-glyph: var(--md-sys-color-on-primary);
  }
  /* threshold crossed: the field floods with the solid tone and the cookie inverts, so the pop is seen as well as felt */
  .reveal[data-crossed] {
    --sw-shape: var(--md-sys-color-surface);
    --sw-glyph: var(--md-sys-color-on-surface);
  }
  .pop :global(.shape) {
    color: var(--sw-shape);
  }
  .pop :global(.content),
  .pop :global(.icon) {
    color: var(--sw-glyph);
  }
</style>
