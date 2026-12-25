<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';

  interface Props {
    checked?: boolean;
    indeterminate?: boolean;
    disabled?: boolean;
    label?: string;
    class?: string;
    force?: string;
    onchange?: (checked: boolean) => void;
    children?: Snippet;
  }
  let {
    checked = $bindable(false),
    indeterminate = $bindable(false),
    disabled = false,
    label,
    class: cls = '',
    force,
    onchange,
    children,
  }: Props = $props();
  let input: HTMLInputElement | undefined = $state();
  $effect(() => {
    if (input) input.indeterminate = indeterminate;
  });
</script>

<label class="cb {cls}" data-force={force} class:disabled>
  <input
    bind:this={input}
    type="checkbox"
    bind:checked
    {disabled}
    aria-label={children ? undefined : label}
    onchange={() => {
      indeterminate = false;
      haptics.tick();
      onchange?.(checked);
    }}
  />
  <span class="box">
    <svg viewBox="0 0 18 18" aria-hidden="true" focusable="false">
      <path class="mark" d="M4.5 9.5l3 3 6-7" pathLength="1" />
      <path class="dash" d="M4.5 9h9" pathLength="1" />
    </svg>
  </span>
  {#if children}<span class="text">{@render children()}</span>{/if}
</label>

<style>
  .cb {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 48px;
    min-width: 48px;
    cursor: pointer;
    font-size: 16px;
    line-height: 24px;
  }
  input {
    position: absolute;
    inset: 0;
    width: 48px;
    height: 48px;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  .box {
    position: relative;
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    flex: none;
  }
  .box::before {
    content: '';
    position: absolute;
    inset: 4px;
    border-radius: 50%;
    background: var(--md-sys-color-on-surface);
    opacity: 0;
    transition: opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  svg {
    position: relative;
    width: 18px;
    height: 18px;
    overflow: visible;
    border: 2px solid var(--md-sys-color-on-surface-variant);
    border-radius: 3px;
    background: transparent;
    box-sizing: content-box;
    margin: -2px;
    transition:
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  path {
    fill: none;
    stroke: var(--md-sys-color-on-primary);
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-dasharray: 1;
    stroke-dashoffset: 1;
    transition: stroke-dashoffset var(--m3e-motion-default-effects-duration) var(--m3e-motion-default-effects-easing);
  }
  input:checked + .box svg,
  input:indeterminate + .box svg {
    background: var(--md-sys-color-primary);
    border-color: var(--md-sys-color-primary);
    border-radius: 6px;
  }
  input:checked + .box .mark,
  input:indeterminate + .box .dash {
    stroke-dashoffset: 0;
  }
  input:indeterminate + .box .mark {
    stroke-dashoffset: 1;
  }
  input:active + .box svg {
    scale: 0.85;
  }
  @media (hover: hover) {
    input:hover:not(:disabled) + .box::before {
      opacity: 0.08;
    }
  }
  .cb[data-force~='hover'] .box::before {
    opacity: 0.08;
  }
  input:focus-visible + .box::before,
  .cb[data-force~='focus'] .box::before {
    opacity: 0.1;
  }
  input:focus-visible + .box,
  .cb[data-force~='focus'] .box {
    outline: 3px solid var(--kit-focus-ring);
    outline-offset: -4px;
    border-radius: 50%;
  }
  .disabled {
    opacity: 0.38;
    cursor: default;
  }
</style>
