<script lang="ts" module>
  import type { IconName } from '../icons/names';
  export interface ShapePickerItem {
    value: string;
    /** Accessible name. */
    label: string;
    icon?: IconName;
    /** Fill of the shape (any CSS colour); default secondary container. */
    color?: string;
    /** Glyph colour on `color`. */
    onColor?: string;
    /** Fill and glyph colour while selected (default: the same as unselected). */
    selectedColor?: string;
    selectedOnColor?: string;
  }
</script>

<script lang="ts">
  import { haptics } from '../haptics';
  import Icon from '../icons/Icon.svelte';
  import { press } from '../motion/actions';
  import type { MaterialShapeName } from '../shapes/morph';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';

  interface Props {
    items: ShapePickerItem[];
    value?: string;
    /** Accessible name of the group. */
    label: string;
    /** Shape of an unselected item. */
    shape?: MaterialShapeName;
    /** The selected item morphs into this one. */
    selectedShape?: MaterialShapeName;
    /** Shape size in px (the hit area is at least 48). */
    size?: number;
    class?: string;
    onchange?: (value: string) => void;
  }
  let {
    items,
    value = $bindable(),
    label,
    shape = 'Circle',
    selectedShape = 'Cookie9Sided',
    size = 48,
    class: cls = '',
    onchange,
  }: Props = $props();

  let group: HTMLElement | undefined = $state();
  const current = $derived(items.some((i) => i.value === value) ? value : items[0]?.value);

  function pick(v: string) {
    if (v === value) return;
    value = v;
    haptics.tick();
    onchange?.(v);
  }
  function key(e: KeyboardEvent, i: number) {
    const dir = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    const next = items[(i + dir + items.length) % items.length]!;
    pick(next.value);
    queueMicrotask(() => group?.querySelector<HTMLElement>(`[data-v="${CSS.escape(next.value)}"]`)?.focus());
  }
</script>

<div class="sp {cls}" role="radiogroup" aria-label={label} bind:this={group} style:--sp-size="{size}px">
  {#each items as it, i (it.value)}
    {@const on = it.value === value}
    <button
      type="button"
      role="radio"
      class="item hit"
      aria-checked={on}
      aria-label={it.label}
      tabindex={it.value === current ? 0 : -1}
      data-v={it.value}
      data-on={on || undefined}
      style:--c={on ? (it.selectedColor ?? it.color) : it.color}
      style:--on={on ? (it.selectedOnColor ?? it.onColor) : it.onColor}
      onclick={() => pick(it.value)}
      onkeydown={(e) => key(e, i)}
      use:press={{ haptic: false }}
    >
      <span class="s"><ShapeMorph from={shape} to={selectedShape} morphed={on} size={size} spring="fastSpatial" /></span>
      <span class="g">
        {#if it.icon}<Icon name={it.icon} size={Math.round(size * 0.48)} fill={on} weight={on ? 600 : 500} />{:else if on}<Icon name="check" size={Math.round(size * 0.48)} weight={700} />{/if}
      </span>
    </button>
  {/each}
</div>

<style>
  .sp {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .item {
    position: relative;
    display: grid;
    place-items: center;
    width: max(var(--sp-size), 48px);
    height: max(var(--sp-size), 48px);
    border-radius: 50%;
    color: var(--on, var(--md-sys-color-on-secondary-container));
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .item:global([data-pressed]) {
    scale: 0.88;
  }
  .s,
  .g {
    grid-area: 1 / 1;
    display: grid;
  }
  .s {
    color: var(--c, var(--md-sys-color-secondary-container));
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .item[data-on] .s {
    scale: 1.08;
  }
  .item:not([data-on]) .s {
    scale: 0.9;
  }
  .g {
    position: relative;
    z-index: 1;
    color: var(--on, var(--md-sys-color-on-secondary-container));
  }
</style>
