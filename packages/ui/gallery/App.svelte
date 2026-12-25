<script lang="ts">
  import type { Component } from 'svelte';
  import { Icon, IconButton, ShapeMorph, SnackbarHost } from '../src';
  import ThemePanel from './ThemePanel.svelte';
  import { PAGES } from './pages';

  const idFromHash = () => (location.hash.replace(/^#\/?/, '') || PAGES[0]!.id);
  let current = $state(idFromHash());
  let Page = $state.raw<Component | null>(null);
  let rtl = $state(false);
  let panelOpen = $state(false);

  $effect(() => {
    const on = () => (current = idFromHash());
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  });
  $effect(() => {
    const def = PAGES.find((p) => p.id === current) ?? PAGES[0]!;
    let live = true;
    def.load().then((m) => {
      if (live) Page = m.default;
    });
    document.title = `${def.title} - the kit UI`;
    return () => {
      live = false;
    };
  });
  $effect(() => {
    document.documentElement.dir = rtl ? 'rtl' : 'ltr';
  });
</script>

<div class="shell">
  <header class="top">
    <a class="brand" href="#/foundations" aria-label="the kit UI gallery home">
      <ShapeMorph from="Cookie9Sided" to="Sunny" morphed={panelOpen} size={40} class="brand-shape" />
      <span class="type-title-large-emph">the kit{' '}<span class="dim">UI</span></span>
    </a>
    <IconButton
      icon="palette"
      label="Theme and motion settings"
      variant="tonal"
      toggle
      bind:selected={panelOpen}
      aria-expanded={panelOpen}
      aria-controls="theme-panel"
    />
  </header>
  <div id="theme-panel" class="panel-wrap" data-open={panelOpen}>
    <div class="panel-in" inert={!panelOpen}><ThemePanel bind:rtl /></div>
  </div>

  <div class="layout">
    <nav class="nav" aria-label="Component families">
      {#each PAGES as p (p.id)}
        <a class="nav-i hit" class:on={p.id === current} href={`#/${p.id}`} aria-current={p.id === current ? 'page' : undefined}>
          <span class="pill hit"><Icon name={p.icon} fill={p.id === current} /></span>
          <span class="t">{p.title}</span>
        </a>
      {/each}
    </nav>
    <main class="main" data-page={current}>
      {#if Page}<Page />{/if}
    </main>
  </div>
</div>
<SnackbarHost />

<style>
  .shell { max-width: 1280px; margin-inline: auto; padding: 12px 16px 0; }
  .top { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding-block: 4px 8px; }
  .brand { display: inline-flex; align-items: center; gap: 12px; min-height: 48px; color: var(--md-sys-color-on-surface); text-decoration: none; }
  .brand :global(.brand-shape) { color: var(--md-sys-color-primary); }
  .dim { color: var(--md-sys-color-primary); }
  .panel-wrap { display: grid; grid-template-rows: 0fr; transition: grid-template-rows var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing); }
  .panel-wrap[data-open='true'] { grid-template-rows: 1fr; margin-bottom: 12px; }
  .panel-in { overflow: hidden; min-height: 0; }
  .layout { display: grid; gap: 12px; grid-template-columns: minmax(0, 1fr); }
  .nav { display: flex; gap: 6px; overflow-x: auto; padding: 4px 2px 12px; scrollbar-width: none; margin-inline: -16px; padding-inline: 16px; }
  .nav::-webkit-scrollbar { display: none; }
  .nav-i { display: inline-flex; flex: none; align-items: center; gap: 8px; height: 40px; padding-inline: 14px 18px; border-radius: 20px; background: var(--md-sys-color-surface-container); color: var(--md-sys-color-on-surface-variant); text-decoration: none; font-size: 14px; font-weight: 600; transition: background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing), border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing); }
  .nav-i.on { background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); border-radius: 14px; }
  .pill { display: grid; place-items: center; }
  .main { min-width: 0; }
  @media (min-width: 840px) {
    .layout { grid-template-columns: 220px minmax(0, 1fr); gap: 32px; }
    .nav { position: sticky; top: 12px; align-self: start; flex-direction: column; overflow: visible; margin: 0; padding: 0; gap: 4px; }
    .nav-i { height: 48px; border-radius: 24px; background: transparent; padding-inline: 16px 20px; }
    .nav-i:hover { background: var(--md-sys-color-surface-container); }
    .nav-i.on { background: var(--md-sys-color-secondary-container); }
  }
</style>
