<script lang="ts">
  import { router } from '@kit/router';
  import { Button, EmptyState, NumberDisplay, StatTile } from '@kit/ui';
  import { act, live } from '../lib/app';

  const id = $derived(router.params.id ?? '');
  const c = live((e) => e.query('counter_get', { counter_id: router.params.id ?? '' }));
  $effect(() => {
    router.titleOverride = c.value?.name ?? null;
    return () => (router.titleOverride = null);
  });
</script>

{#if c.error}
  <EmptyState icon="search" title="Counter not found" description={c.error} />
{:else if c.value}
  <div class="hero" data-vt-hero>
    <NumberDisplay value={c.value.total} />
  </div>
  <div class="tiles">
    <StatTile tone="primary" icon="task_alt" label="Increments" value={c.value.increments} size={32} />
  </div>
  <div class="row">
    <Button onclick={() => act('counter_incr', { counter_id: id }, { message: '+1', undoable: true })}>Add one</Button>
    <Button variant="tonal" onclick={() => act('counter_incr', { counter_id: id, by: -1 }, { message: '-1', undoable: true })}>Remove one</Button>
    <Button variant="outlined" onclick={() => act('counter_undo', { counter_id: id }, { message: 'Undone' })}>Undo</Button>
  </div>
{/if}

<style>
  .hero { display: grid; place-items: center; padding: 32px 0; font-size: 64px; }
  .tiles { display: grid; gap: 12px; margin-bottom: 24px; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; }
</style>
