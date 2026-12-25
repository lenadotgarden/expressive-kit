<script lang="ts">
  import type { Snippet } from 'svelte';
  import { uiLabels } from '../labels.svelte';
  import { viewport } from '../overlay/viewport.svelte';
  import BottomSheet from './BottomSheet.svelte';
  import Dialog from './Dialog.svelte';
  import SideSheet from './SideSheet.svelte';

  interface Props {
    open?: boolean;
    title: string;
    /** Compact windows: a bottom sheet (default) or a fullscreen dialog (long multi-step flows). */
    compact?: 'bottom' | 'fullscreen';
    /** Expanded windows (>= 840 px): a centred dialog (default) or a side sheet. */
    expanded?: 'dialog' | 'side';
    /** Dialog width on expanded windows, px. */
    width?: number;
    /** Bottom sheet resting heights (fractions of the viewport). */
    snaps?: number[];
    /** Bottom sheet only: as tall as the content (up to the largest snap). */
    fit?: boolean;
    /** Accessible name of the dialog's close button. */
    closeLabel?: string;
    /** Accessible name of the bottom sheet's drag handle. */
    handleLabel?: string;
    dismissible?: boolean;
    onclose?: () => void;
    actions?: Snippet;
    children: Snippet;
    class?: string;
  }
  let {
    open = $bindable(false),
    title,
    compact = 'bottom',
    expanded = 'dialog',
    width = 560,
    snaps = [0.7],
    fit = false,
    closeLabel,
    handleLabel,
    dismissible = true,
    onclose,
    actions,
    children,
    class: cls = '',
  }: Props = $props();
</script>

<!-- One API for every overlay: phones get the thumb-friendly sheet, large windows a dialog or side sheet. -->
{#if viewport.expanded}
  {#if expanded === 'side'}
    <SideSheet bind:open {title} {onclose} {actions} closeLabel={closeLabel ?? uiLabels.close} class={cls}>{@render children()}</SideSheet>
  {:else}
    <Dialog bind:open {title} {onclose} {actions} {width} closeLabel={closeLabel ?? uiLabels.close} {dismissible} class="sheet-dialog {cls}">{@render children()}</Dialog>
  {/if}
{:else if compact === 'fullscreen'}
  <Dialog bind:open fullscreen {title} {onclose} {actions} {dismissible} class={cls}>{@render children()}</Dialog>
{:else}
  <BottomSheet bind:open {title} {snaps} {fit} {onclose} {dismissible} handleLabel={handleLabel ?? uiLabels.sheetHandle} class={cls}>
    {@render children()}
    {#if actions}<div class="sheet-actions">{@render actions()}</div>{/if}
  </BottomSheet>
{/if}

<style>
  .sheet-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-block-start: 16px;
  }
</style>
