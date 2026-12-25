<script lang="ts">
  import { Card, EmptyState, ListItem } from '@kit/ui';
  import { live } from '../lib/app';

  // `period_close` is a sealed command: it is minted by the server only and hash chained. The local engine
  // lists what the server has sealed (after a sync) and verifies the chain itself.
  const periods = live((e) => e.query('period_list', {}));
  const chain = live((e) => e.verifyChain());
</script>

<Card variant="filled">
  <p class="type-body-medium" data-testid="chain-status">
    Chain: {chain.value?.ok ? `verified, ${chain.value.len ?? 0} link(s)` : `broken: ${chain.value?.error ?? 'unknown'}`}
  </p>
</Card>
{#if periods.value && periods.value.periods.length === 0}
  <EmptyState icon="history" title="No closed period" description="Closing a period is done on the server (admin scope) and appears here after sync." />
{/if}
<ul>
  {#each periods.value?.periods ?? [] as p (p.seq)}
    <li><ListItem headline={p.label} supporting={`#${p.seq}  ${p.hash.slice(0, 12)}`} trailingText={String(p.grand_total)} /></li>
  {/each}
</ul>

<style>
  ul { list-style: none; padding: 0; margin: 12px 0; }
</style>
