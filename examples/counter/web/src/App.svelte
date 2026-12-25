<script lang="ts">
  import { KeepAlive, configureRouter, navigate, router, startRouter } from '@kit/router';
  import { NavigationBar, SnackbarHost, TopAppBar, IconButton } from '@kit/ui';
  import { onMount } from 'svelte';
  import { app, boot } from './lib/app';
  import { nav } from './routes';

  configureRouter({ paneSections: [] });

  onMount(() => {
    void boot();
    return startRouter();
  });

  const items = $derived(nav.map((r) => ({ id: r.name, label: r.titleKey, icon: (r.icon ?? 'task_alt') as 'task_alt' })));
  const Current = $derived(router.screen);
  const title = $derived(router.titleOverride ?? router.match.route.titleKey);
  const top = $derived(router.match.route.level === 'top');
</script>

<div class="shell" data-ready={app.ready || undefined}>
  <TopAppBar {title} variant="small">
    {#snippet navigation()}
      {#if !top}<IconButton icon="arrow_back" label="Back" onclick={() => history.back()} />{/if}
    {/snippet}
  </TopAppBar>

  <main id="main">
    {#if app.bootError}
      <p role="alert">The engine could not start: {app.bootError}</p>
    {:else if !app.ready}
      <p>Loading...</p>
    {:else}
      {#each router.pool as p (p.name)}<KeepAlive name={p.name} component={p.component} />{/each}
      {#if !router.poolActive && Current}
        {#key router.screenKey}<Current />{/key}
      {/if}
    {/if}
  </main>

  <NavigationBar attached {items} value={router.match.route.section === 'ledger' ? 'ledger' : 'home'} onchange={(id) => navigate(id === 'ledger' ? '/ledger' : '/')} />
  <SnackbarHost />
</div>

<style>
  .shell { min-height: 100dvh; display: flex; flex-direction: column; background: var(--md-sys-color-surface); color: var(--md-sys-color-on-surface); }
  main { flex: 1; padding: 8px 16px 112px; }
</style>
