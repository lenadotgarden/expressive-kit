<script lang="ts">
  import { Button, Fab, IconButton, NavigationBar, NavigationRail, Tabs, TopAppBar, type NavItem, type TabItem } from '../../src';
  import Section from '../Section.svelte';

  const items: NavItem[] = [
    { id: 'today', label: 'Today', icon: 'today' },
    { id: 'items', label: 'Items', icon: 'task_alt', badge: 3 },
    { id: 'last', label: 'Last time', icon: 'history' },
    { id: 'days', label: 'Days since', icon: 'timer' },
    { id: 'me', label: 'Me', icon: 'person', badge: true },
  ];
  const tabs: TabItem[] = [
    { id: 'all', label: 'All', icon: 'grid_view' },
    { id: 'pro', label: 'Pro', icon: 'work' },
    { id: 'perso', label: 'Perso', icon: 'favorite' },
    { id: 'sante', label: 'Sante', icon: 'health_and_safety', badge: 2 },
    { id: 'maison', label: 'Maison', icon: 'home' },
  ];
  let nav = $state('today');
  let rail = $state('items');
  let expanded = $state(false);
  let tab = $state('all');
  let tab2 = $state('pro');
  let scroller = $state<HTMLElement | null>(null);
  let variant = $state<'small' | 'center' | 'medium' | 'large'>('large');
</script>

<div class="g-page">
  <Section title="Tabs" note="Primary (icon over label, 4 px indicator) and secondary. The indicator slides on the default spatial spring; arrows, Home and End move between tabs.">
    <Tabs items={tabs} bind:value={tab} label="Sections" idPrefix="a" panels />
    <div id="a-panel-{tab}" role="tabpanel" aria-labelledby="a-tab-{tab}" class="panel">Panel: {tab}</div>
    <Tabs items={tabs.slice(0, 3)} bind:value={tab2} variant="secondary" label="Sections secondary" idPrefix="b" />
  </Section>

  <Section title="Navigation bar" note="Phone bottom bar. The active pill grows from a dot, the icon fills, pressing squares the pill.">
    <div class="frame phone"><NavigationBar {items} bind:value={nav} label="Primary, all labels" /></div>
    <div class="frame phone"><NavigationBar {items} bind:value={nav} labels="active" label="Primary, active label only" /></div>
    <div class="frame phone"><NavigationBar {items} bind:value={nav} attached label="Primary, attached (top corners rounded, blurred)" /></div>
  </Section>

  <Section title="Navigation rail" note="Desktop rail, collapsed (96) or expanded (240) with the menu button, FAB slot on top.">
    <div class="frame rail">
      <NavigationRail {items} bind:value={rail} bind:expanded label="Primary, rail">
        {#snippet top(exp)}<Fab icon="add" label="New" extended={exp} tone="tertiary" />{/snippet}
      </NavigationRail>
      <div class="rail-main"><b class="type-title-large-emph">{items.find((i) => i.id === rail)?.label}</b><span class="g-cap">expanded: {expanded}</span></div>
    </div>
  </Section>

  <Section title="Top app bar" note="Small, center, medium and large flexible. Scroll inside the frame: the large title collapses into the bar and its weight eases from 800 to 500.">
    <div class="g-grid">
      {#each ['small', 'center', 'medium', 'large'] as v}
        <Button size="xs" variant={variant === v ? 'filled' : 'tonal'} onclick={() => (variant = v as typeof variant)}>{v}</Button>
      {/each}
    </div>
    <div class="frame scrolling" bind:this={scroller}>
      {#key variant}
        <TopAppBar title="Today" subtitle="Saturday, 19 December" {variant} {scroller}>
          {#snippet navigation()}<IconButton icon="menu" label="Menu" />{/snippet}
          {#snippet actions()}<IconButton icon="search" label="Search" /><IconButton icon="more_vert" label="More" />{/snippet}
        </TopAppBar>
      {/key}
      {#each Array.from({ length: 14 }) as _, i}
        <div class="row">Row {i + 1}</div>
      {/each}
    </div>
  </Section>
</div>

<style>
  .panel { padding: 16px; border-radius: 16px; background: var(--md-sys-color-surface-container-low); }
  .frame { border-radius: 28px; overflow: hidden; background: var(--md-sys-color-surface); border: 1px solid var(--md-sys-color-outline-variant); }
  .phone { max-width: 420px; }
  .rail { display: flex; min-height: 420px; }
  .rail-main { display: grid; place-content: center; flex: 1; gap: 4px; padding: 16px; justify-items: center; }
  .scrolling { height: 380px; overflow-y: auto; position: relative; max-width: 420px; }
  .row { padding: 18px 20px; border-top: 1px solid var(--md-sys-color-outline-variant); }
</style>
