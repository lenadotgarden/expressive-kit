<script lang="ts">
  import type { Snippet } from 'svelte';
  import NumberDisplay from '../components/NumberDisplay.svelte';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import type { MaterialShapeName } from '../shapes/morph';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';

  interface Props {
    label: string;
    /** A number animates its digits; a string is shown as is. */
    value: number | string;
    unit?: string;
    icon?: IconName;
    tone?: 'surface' | 'primary' | 'secondary' | 'tertiary' | 'inverse';
    /** Number size in px. */
    size?: number;
    /** Decorative corner shape. */
    shape?: MaterialShapeName;
    children?: Snippet;
    class?: string;
  }
  let { label, value, unit, icon, tone = 'surface', size = 40, shape = 'Cookie9Sided', children, class: cls = '' }: Props = $props();
</script>

<div class="st {cls}" data-tone={tone}>
  <span class="deco" aria-hidden="true"><ShapeMorph from={shape} to={shape} size={104} /></span>
  <span class="lb type-label-large">{#if icon}<Icon name={icon} size={18} fill />{/if}{label}</span>
  <span class="val">
    {#if typeof value === 'number'}
      <NumberDisplay {value} {size} weight={780} {unit} label="{value}{unit ? ` ${unit}` : ''}" />
    {:else}
      <b style:font-size="{size}px">{value}</b>{#if unit}<i>{unit}</i>{/if}
    {/if}
  </span>
  {#if children}<span class="cap type-body-small">{@render children()}</span>{/if}
</div>

<style>
  .st {
    --bg: var(--md-sys-color-surface-container-high);
    --fg: var(--md-sys-color-on-surface);
    --deco: var(--md-sys-color-surface-container-highest);
    position: relative;
    isolation: isolate;
    display: grid;
    align-content: space-between;
    gap: 6px;
    min-height: 116px;
    padding: 14px 16px 16px;
    border-radius: 28px;
    background: var(--bg);
    color: var(--fg);
    overflow: hidden;
  }
  .st[data-tone='primary'] {
    --bg: var(--md-sys-color-primary-container);
    --fg: var(--md-sys-color-on-primary-container);
    --deco: color-mix(in srgb, var(--md-sys-color-primary) 18%, transparent);
  }
  .st[data-tone='secondary'] {
    --bg: var(--md-sys-color-secondary-container);
    --fg: var(--md-sys-color-on-secondary-container);
    --deco: color-mix(in srgb, var(--md-sys-color-secondary) 20%, transparent);
  }
  .st[data-tone='tertiary'] {
    --bg: var(--md-sys-color-tertiary-container);
    --fg: var(--md-sys-color-on-tertiary-container);
    --deco: color-mix(in srgb, var(--md-sys-color-tertiary) 20%, transparent);
  }
  .st[data-tone='inverse'] {
    --bg: var(--md-sys-color-primary);
    --fg: var(--md-sys-color-on-primary);
    --deco: color-mix(in srgb, var(--md-sys-color-on-primary) 16%, transparent);
  }
  .deco {
    position: absolute;
    inset-inline-end: -26px;
    inset-block-start: -26px;
    z-index: -1;
    color: var(--deco);
    rotate: 14deg;
  }
  .lb {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 600;
  }
  .val {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    line-height: 1;
  }
  .val b {
    font-weight: 780;
    letter-spacing: -0.02em;
    font-stretch: 90%;
  }
  .val i {
    font-style: normal;
    font-weight: 600;
    font-size: 15px;
  }
  .cap {
    font-weight: 500;
  }
</style>
