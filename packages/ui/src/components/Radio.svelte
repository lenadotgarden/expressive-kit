<script lang="ts">
  import type { Snippet } from 'svelte';
  import { haptics } from '../haptics';

  interface Props {
    /** Value of this radio. */
    value: string;
    /** Selected value of the group (bind it). */
    group?: string;
    name?: string;
    disabled?: boolean;
    label?: string;
    class?: string;
    force?: string;
    children?: Snippet;
  }
  let { value, group = $bindable(''), name, disabled = false, label, class: cls = '', force, children }: Props = $props();
</script>

<label class="rd {cls}" class:disabled data-force={force}>
  <input type="radio" {name} {value} bind:group {disabled} aria-label={children ? undefined : label} onchange={() => haptics.tick()} />
  <span class="ring"><span class="dot"></span></span>
  {#if children}<span class="text">{@render children()}</span>{/if}
</label>

<style>
  .rd {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: 48px;
    min-width: 48px;
    cursor: pointer;
    font-size: 16px;
    line-height: 24px;
    gap: 4px;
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
  .ring {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 20px;
    margin: 14px;
    border: 2px solid var(--md-sys-color-on-surface-variant);
    border-radius: 50%;
    transition: border-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .ring::before {
    content: '';
    position: absolute;
    inset: -12px;
    border-radius: 50%;
    background: var(--md-sys-color-on-surface);
    opacity: 0;
    transition: opacity var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--md-sys-color-primary);
    scale: 0;
    transition: scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  input:checked + .ring {
    border-color: var(--md-sys-color-primary);
  }
  input:checked + .ring .dot {
    scale: 1;
  }
  input:active + .ring .dot {
    scale: 0.8;
  }
  @media (hover: hover) {
    input:hover:not(:disabled) + .ring::before {
      opacity: 0.08;
    }
  }
  .rd[data-force~='hover'] .ring::before {
    opacity: 0.08;
  }
  input:focus-visible + .ring::before,
  .rd[data-force~='focus'] .ring::before {
    opacity: 0.1;
  }
  input:focus-visible + .ring,
  .rd[data-force~='focus'] .ring {
    outline: 3px solid var(--kit-focus-ring);
    outline-offset: 3px;
  }
  .disabled {
    opacity: 0.38;
    cursor: default;
  }
</style>
