<script lang="ts">
  import type { Snippet } from 'svelte';
  interface Props { title: string; note?: string; id?: string; children: Snippet }
  let { title, note, id, children }: Props = $props();
</script>

<section class="sec" {id}>
  <header>
    <h2 class="type-title-large-emph">{title}</h2>
    {#if note}<p class="type-body-medium note">{note}</p>{/if}
  </header>
  <div class="body">{@render children()}</div>
</section>

<style>
  .sec { display: grid; gap: 16px; min-width: 0; }
  h2 { color: var(--md-sys-color-on-surface); }
  .note { color: var(--md-sys-color-on-surface-variant); max-width: 62ch; margin-top: 4px; }
  .body { display: grid; gap: 20px; min-width: 0; }
</style>
