<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import { press, ripple } from '../motion/actions';
  import { motion } from '../motion/settings.svelte';
  import { SpringAnimator } from '../motion/spring';
  import type { MaterialShapeName } from '../shapes/morph';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';
  import { clamp, rubber } from '../util';

  export interface SwipeAction {
    icon: IconName;
    label: string;
    /** Colour role family used for the revealed background. */
    tone?: 'primary' | 'secondary' | 'tertiary';
    onaction: () => void;
  }
  interface Props {
    headline: string;
    supporting?: string;
    overline?: string;
    leadingIcon?: IconName;
    /** Shape behind the leading icon (any Material shape). */
    leadingShape?: MaterialShapeName;
    leadingColor?: string;
    leadingOn?: string;
    leading?: Snippet;
    trailing?: Snippet;
    trailingText?: string;
    selected?: boolean;
    href?: string;
    onclick?: (e: MouseEvent) => void;
    /** Revealed when swiping toward the end (right in LTR). Typically "complete". */
    startAction?: SwipeAction;
    /** Revealed when swiping toward the start (left in LTR). Typically "skip". */
    endAction?: SwipeAction;
    class?: string;
    force?: string;
  }
  let {
    headline,
    supporting,
    overline,
    leadingIcon,
    leadingShape = 'Circle',
    leadingColor,
    leadingOn,
    leading,
    trailing,
    trailingText,
    selected = false,
    href,
    onclick,
    startAction,
    endAction,
    class: cls = '',
    force,
  }: Props = $props();

  const swipeable = $derived(!!startAction || !!endAction);
  const interactive = $derived(!!href || !!onclick);
  const THRESHOLD = 88;
  let dx = $state(0);
  let dragging = $state(false);
  let crossed = $state(false);
  let rowEl: HTMLElement | undefined = $state();
  let x0 = 0;
  let y0 = 0;
  let started = false;
  let moved = false;
  let samples: Array<[number, number]> = [];
  const anim = new SpringAnimator(motion.spring('defaultSpatial'), 0, (v) => {
    dx = v;
  });

  const dir = () => (getComputedStyle(rowEl!).direction === 'rtl' ? -1 : 1);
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
      if (Math.abs(ddx) > 10 && Math.abs(ddx) > Math.abs(ddy) * 1.4) {
        dragging = true;
        moved = true;
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      } else if (Math.abs(ddy) > 10) {
        started = false;
        return;
      } else return;
    }
    const w = rowEl?.clientWidth ?? 360;
    const d = dir();
    const logical = ddx * d; // positive = toward the end (start action)
    const allowed = logical > 0 ? !!startAction : !!endAction;
    const eased = allowed ? Math.sign(logical) * Math.min(Math.abs(logical), THRESHOLD) + Math.sign(logical) * rubber(Math.max(0, Math.abs(logical) - THRESHOLD), w * 0.5) : Math.sign(logical) * rubber(Math.abs(logical), 80, 0.4);
    dx = eased;
    const wasCrossed = crossed;
    crossed = allowed && Math.abs(eased) >= THRESHOLD - 1;
    if (crossed && !wasCrossed) haptics.confirm();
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
  function click(e: MouseEvent) {
    if (moved) {
      e.preventDefault();
      e.stopPropagation();
      moved = false;
      return;
    }
    onclick?.(e);
  }
  function key(e: KeyboardEvent) {
    if (!e.altKey || !swipeable) return;
    const d = dir();
    const toward = (e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0) * d;
    const act = toward > 0 ? startAction : toward < 0 ? endAction : undefined;
    if (act) {
      e.preventDefault();
      haptics.success();
      act.onaction();
    }
  }
  const revealed = $derived(dx > 0 ? startAction : dx < 0 ? endAction : undefined);
  const mag = $derived(Math.abs(dx));
  const tag = $derived(href ? 'a' : interactive ? 'button' : 'div');
</script>

<div
  class="li-root {cls}"
  data-swipe={swipeable || undefined}
  data-dragging={dragging || undefined}
  bind:this={rowEl}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onkeydown={key}
  role="presentation"
>
  {#if swipeable}
    <div class="reveal" aria-hidden="true" data-side={dx > 0 ? 'start' : dx < 0 ? 'end' : 'none'} data-tone={revealed?.tone ?? 'primary'} data-crossed={crossed || undefined}>
      {#if revealed}
        <span class="pop" style:scale={clamp(0.5 + mag / THRESHOLD / 2, 0.5, 1) * (crossed ? 1.22 : 1)} style:opacity={clamp(mag / 40, 0, 1)}>
          <ShapeMorph from="Circle" to="Cookie9Sided" morphed={crossed} size={44}>
            <Icon name={revealed.icon} size={22} fill={crossed} />
          </ShapeMorph>
        </span>
      {/if}
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <svelte:element
    this={tag}
    class="row sl"
    class:selected
    class:interactive
    data-force={force}
    style:translate={dx ? `${dx}px 0` : undefined}
    href={href}
    type={tag === 'button' ? 'button' : undefined}
    aria-pressed={tag === 'button' && selected ? true : undefined}
    aria-keyshortcuts={swipeable ? 'Alt+ArrowLeft Alt+ArrowRight' : undefined}
    onclick={click}
    use:press={{ disabled: !interactive, haptic: false }}
    use:ripple={{ disabled: !interactive }}
  >
    {#if leading}
      <span class="lead">{@render leading()}</span>
    {:else if leadingIcon}
      <span class="lead" style:--shape-bg={leadingColor ?? 'var(--md-sys-color-primary-container)'} style:color={leadingOn ?? 'var(--md-sys-color-on-primary-container)'}>
        <ShapeMorph from={leadingShape} to={leadingShape} mode="clip" size={40}><Icon name={leadingIcon} size={22} /></ShapeMorph>
      </span>
    {/if}
    <span class="txt">
      {#if overline}<span class="overline">{overline}</span>{/if}
      <span class="head">{headline}</span>
      {#if supporting}<span class="sup">{supporting}</span>{/if}
    </span>
    {#if trailingText}<span class="tt">{trailingText}</span>{/if}
    {#if trailing}<span class="trail">{@render trailing()}</span>{/if}
  </svelte:element>
</div>

<style>
  .li-root {
    position: relative;
    border-radius: 20px;
    overflow: clip;
    touch-action: pan-y;
  }
  .reveal {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    padding-inline: 20px;
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
    transition: background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .reveal[data-tone='secondary'] { background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); }
  .reveal[data-tone='tertiary'] { background: var(--md-sys-color-tertiary-container); color: var(--md-sys-color-on-tertiary-container); }
  .reveal[data-side='end'] { justify-content: flex-end; }
  .reveal[data-side='none'] { visibility: hidden; }
  .reveal[data-crossed] { filter: saturate(1.2); }
  .pop {
    display: grid;
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .pop :global(.shape) { color: var(--md-sys-color-surface-container-lowest); }
  .reveal[data-tone='primary'] .pop :global(.shape) { color: var(--md-sys-color-primary); }
  .reveal[data-tone='primary'] .pop { color: var(--md-sys-color-on-primary); }
  .reveal[data-tone='secondary'] .pop :global(.shape) { color: var(--md-sys-color-secondary); }
  .reveal[data-tone='secondary'] .pop { color: var(--md-sys-color-on-secondary); }
  .reveal[data-tone='tertiary'] .pop :global(.shape) { color: var(--md-sys-color-tertiary); }
  .reveal[data-tone='tertiary'] .pop { color: var(--md-sys-color-on-tertiary); }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 16px;
    width: 100%;
    min-height: 56px;
    padding: 8px 16px;
    text-align: start;
    text-decoration: none;
    color: var(--md-sys-color-on-surface);
    background: var(--md-sys-color-surface);
    border-radius: inherit;
    will-change: translate;
  }
  .li-root[data-dragging] .row {
    cursor: grabbing;
  }
  .row.selected {
    background: var(--md-sys-color-secondary-container);
    color: var(--md-sys-color-on-secondary-container);
  }
  .row.selected .sup,
  .row.selected .overline,
  .row.selected .tt {
    color: inherit;
  }
  .lead {
    display: grid;
    place-items: center;
    flex: none;
  }
  .txt {
    display: grid;
    flex: 1;
    min-width: 0;
    gap: 0;
  }
  .overline { font-size: 11px; line-height: 16px; letter-spacing: 0.5px; font-weight: 600; color: var(--md-sys-color-on-surface-variant); }
  .head { font-size: 16px; line-height: 24px; letter-spacing: 0.5px; font-weight: 500; overflow-wrap: anywhere; }
  .sup { font-size: 14px; line-height: 20px; letter-spacing: 0.25px; color: var(--md-sys-color-on-surface-variant); }
  .tt { font-size: 12px; line-height: 16px; letter-spacing: 0.5px; font-weight: 600; color: var(--md-sys-color-on-surface-variant); white-space: nowrap; }
  .trail { display: flex; align-items: center; flex: none; }
</style>
