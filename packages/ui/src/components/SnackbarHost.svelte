<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { haptics } from '../haptics';
  import { motion } from '../motion/settings.svelte';
  import Button from './Button.svelte';
  import IconButton from './IconButton.svelte';
  import { toasts } from './toast.svelte';

  let paused = $state(false);
  const cur = $derived(toasts.current);

  $effect(() => {
    const t = cur;
    if (!t || !t.duration || paused) return;
    const id = setTimeout(() => toasts.dismiss(t.id), t.duration);
    return () => clearTimeout(id);
  });
  $effect(() => {
    if (cur) haptics.tick();
  });
  function enter(node: HTMLElement) {
    if (motion.reduced) return;
    node.animate?.([{ translate: '0 140%', opacity: 0, scale: '0.94' }, { translate: '0 0', opacity: 1, scale: '1' }], { duration: motion.linear('defaultSpatial').durationMs, easing: motion.linear('defaultSpatial').easing });
  }
</script>

<div class="host" aria-live="polite" aria-atomic="true" role="status">
  {#key cur?.id}
    {#if cur}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="snack"
        use:enter
        onpointerenter={() => (paused = true)}
        onpointerleave={() => (paused = false)}
        onfocusin={() => (paused = true)}
        onfocusout={() => (paused = false)}
      >
        <span class="msg">{cur.message}</span>
        {#if cur.actionLabel}
          <Button
            variant="text"
            size="xs"
            class="act"
            onclick={() => {
              cur?.onaction?.();
              toasts.dismiss(cur?.id);
            }}>{cur.actionLabel}</Button
          >
        {/if}
        {#if cur.closable}
          <IconButton icon="close" label={uiLabels.dismiss} size="xs" onclick={() => toasts.dismiss(cur?.id)} />
        {/if}
      </div>
    {/if}
  {/key}
</div>

<style>
  .host {
    position: fixed;
    inset-inline: 0;
    /* env() inside calc() of a fixed `bottom` mis-places the box in current Chromium: keep env() in padding. */
    bottom: calc(16px + var(--kit-snackbar-offset, 0px));
    padding-bottom: env(safe-area-inset-bottom, 0px);
    z-index: 3000;
    display: flex;
    justify-content: center;
    padding-inline: 16px;
    pointer-events: none;
  }
  .snack {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 48px;
    width: min(100%, 560px);
    padding: 6px 8px 6px 16px;
    border-radius: 16px;
    background: var(--md-sys-color-inverse-surface);
    color: var(--md-sys-color-inverse-on-surface);
    box-shadow: var(--md-sys-elevation-3);
  }
  .msg {
    flex: 1;
    font-size: 14px;
    line-height: 20px;
    letter-spacing: 0.25px;
    font-weight: 500;
    padding-block: 6px;
  }
  .snack :global(.act) {
    --fg: var(--md-sys-color-inverse-primary);
  }
  .snack :global(.ib) {
    --fg: var(--md-sys-color-inverse-on-surface);
  }
</style>
