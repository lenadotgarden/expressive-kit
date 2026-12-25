<script lang="ts">
  import { navigate } from '@kit/router';
  import { Button, Dialog, EmptyState, Fab, IconButton, ListItem, Sheet, TextField } from '@kit/ui';
  import { act, live } from '../lib/app';

  const list = live((e) => e.query('counter_list', {}));
  let adding = $state(false);
  let name = $state('');
  let deleting = $state<{ id: string; name: string } | null>(null);

  async function create() {
    const n = name.trim();
    if (!n) return;
    const c = await act('counter_create', { name: n }, { message: `Created ${n}` });
    if (c) {
      adding = false;
      name = '';
    }
  }
  const incr = (id: string) => act('counter_incr', { counter_id: id }, { message: '+1', undoable: true });
  async function remove() {
    if (!deleting) return;
    await act('counter_delete', { counter_id: deleting.id }, { message: `Deleted ${deleting.name}` });
    deleting = null;
  }
</script>

<section aria-label="Counters">
  <p class="total type-title-medium" data-testid="grand-total">Total: {list.value?.grand_total ?? 0}</p>
  {#if list.value && list.value.counters.length === 0}
    <EmptyState icon="add_task" title="No counters yet" description="Add one to start counting." />
  {/if}
  <ul class="rows">
    {#each list.value?.counters ?? [] as c (c.id)}
      <li data-testid="counter-row" data-name={c.name}>
        <ListItem
          headline={c.name}
          supporting="{c.increments} increments"
          trailingText={String(c.total)}
          onclick={() => navigate(`/counters/${c.id}`)}
        >
          {#snippet trailing()}
            <span class="count" data-testid="count">{c.total}</span>
            <IconButton icon="add" label={`Add one to ${c.name}`} onclick={(e) => { e.stopPropagation(); void incr(c.id); }} />
            <IconButton icon="delete" label={`Delete ${c.name}`} onclick={(e) => { e.stopPropagation(); deleting = { id: c.id, name: c.name }; }} />
          {/snippet}
        </ListItem>
      </li>
    {/each}
  </ul>
</section>

<Fab icon="add" label="New counter" extended onclick={() => (adding = true)} class="fab" />

<Sheet bind:open={adding} title="New counter">
  <form onsubmit={(e) => { e.preventDefault(); void create(); }}>
    <TextField label="Name" bind:value={name} autocomplete="off" />
    <div class="row"><Button type="submit" disabled={!name.trim()}>Create</Button></div>
  </form>
</Sheet>

<Dialog open={deleting !== null} title="Delete this counter?" onclose={() => (deleting = null)}>
  <p>{deleting?.name} and its increments disappear from every view. The facts stay in the log.</p>
  {#snippet actions()}
    <Button variant="text" onclick={() => (deleting = null)}>Cancel</Button>
    <Button onclick={remove}>Delete</Button>
  {/snippet}
</Dialog>

<style>
  .rows { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
  .count { font-variant-numeric: tabular-nums; min-width: 2ch; text-align: end; }
  .row { margin-top: 16px; display: flex; justify-content: flex-end; }
  :global(.fab) { position: fixed; right: 16px; bottom: 96px; }
</style>
