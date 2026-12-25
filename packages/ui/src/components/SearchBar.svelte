<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import type { Snippet } from 'svelte';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import IconButton from './IconButton.svelte';

  interface Props {
    value?: string;
    placeholder?: string;
    label?: string;
    leadingIcon?: IconName;
    /** Trailing actions (avatar, mic ...). */
    trailing?: Snippet;
    /** Static button that only opens a SearchView (no typing in the bar itself). */
    opener?: boolean;
    /** Expose the bar as a `search` landmark (only for the main search of a page; landmarks must be unique). */
    landmark?: boolean;
    onopen?: (origin: HTMLElement) => void;
    onsubmit?: (value: string) => void;
    class?: string;
    force?: string;
  }
  let {
    value = $bindable(''),
    placeholder,
    label,
    leadingIcon = 'search',
    trailing,
    opener = false,
    landmark = false,
    onopen,
    onsubmit,
    class: cls = '',
    force,
  }: Props = $props();
  let root: HTMLElement | undefined = $state();
</script>

<div bind:this={root} class="sb {cls}" data-force={force} role={landmark ? 'search' : undefined}>
  <span class="lead"><Icon name={leadingIcon} /></span>
  {#if opener}
    <button type="button" class="open sl" onclick={() => root && onopen?.(root)} aria-haspopup="dialog">
      <span class="ph">{value || (placeholder ?? uiLabels.search)}</span>
    </button>
  {:else}
    <input
      type="search"
      bind:value
      placeholder={placeholder ?? uiLabels.search}
      aria-label={label ?? uiLabels.search}
      enterkeyhint="search"
      onkeydown={(e) => e.key === 'Enter' && onsubmit?.(value)}
    />
    {#if value}
      <IconButton icon="close" label={uiLabels.clear} size="xs" onclick={() => (value = '')} />
    {/if}
  {/if}
  {#if trailing}<span class="trail">{@render trailing()}</span>{/if}
</div>

<style>
  .sb {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 56px;
    padding-inline: 16px 12px;
    border-radius: 28px;
    background: var(--md-sys-color-surface-container-high);
    color: var(--md-sys-color-on-surface-variant);
    box-shadow: var(--md-sys-elevation-1);
    transition:
      box-shadow var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .sb:focus-within,
  .sb[data-force~='focus'] {
    box-shadow: var(--md-sys-elevation-3);
    background: var(--md-sys-color-surface-container-highest);
    outline: 3px solid var(--kit-focus-ring);
    outline-offset: 2px;
  }
  input {
    flex: 1;
    min-width: 0;
    height: 56px;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--md-sys-color-on-surface);
    font-size: 16px;
    letter-spacing: 0.5px;
  }
  input::placeholder,
  .ph {
    color: var(--md-sys-color-on-surface-variant);
  }
  input::-webkit-search-cancel-button {
    display: none;
  }
  .open {
    flex: 1;
    height: 56px;
    text-align: start;
    font-size: 16px;
    letter-spacing: 0.5px;
    border-radius: 28px;
    margin-inline: -8px;
    padding-inline: 8px;
    outline-offset: 4px;
  }
  .lead,
  .trail {
    display: grid;
    place-items: center;
    flex: none;
  }
</style>
