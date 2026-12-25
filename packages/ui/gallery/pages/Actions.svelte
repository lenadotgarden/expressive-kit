<script lang="ts">
  import { Badge, Button, Chip, Fab, FabMenu, SplitButton, type FabMenuItem, toast } from '../../src';
  import Section from '../Section.svelte';

  let ext = $state(true);
  let fabOpen = $state(false);
  let tags = $state(['Morning', 'Reading', 'Walk']);
  let filters = $state({ week: true, month: false, year: false, all: false });
  const items: FabMenuItem[] = [
    { icon: 'task_alt', label: 'New item', onselect: () => toast('New item') },
    { icon: 'schedule', label: 'Last time', onselect: () => toast('Last time') },
    { icon: 'timer', label: 'Days since', onselect: () => toast('Days since') },
  ];
  const menu = [
    { label: 'Log with note', icon: 'edit' as const },
    { label: 'Log yesterday', icon: 'history' as const },
    { label: 'Pause', icon: 'pause' as const, divider: true },
  ];
  const TONES = ['primary', 'secondary', 'tertiary', 'surface'] as const;
</script>

<div class="g-page">
  <Section title="FAB" note="Small 40, baseline 56, medium 80, large 96. The extended FAB opens its label with the default spatial spring.">
    <div class="g-grid">
      {#each TONES as t}<Fab tone={t} icon="add" label="Add item" />{/each}
      <Fab icon="add" label="Add" size="small" />
      <Fab icon="add" label="Add" size="medium" />
      <Fab icon="add" label="Add" size="large" />
    </div>
    <div class="g-grid">
      <Fab icon="add" label="Add item" extended={ext} />
      <Fab icon="edit" label="Compose" extended={ext} tone="tertiary" />
      <Button variant="tonal" size="s" toggle bind:selected={ext}>Extended</Button>
    </div>
  </Section>

  <Section title="FAB menu" note="Items stagger in with the default spatial spring; Escape closes, arrows move between items.">
    <div class="fabbox"><FabMenu {items} bind:open={fabOpen} label="Create" /></div>
  </Section>

  <Section title="Split button" note="A primary action plus a menu. The trailing half becomes a circle while the menu is open.">
    <div class="g-grid">
      <SplitButton label="Log now" icon="check" items={menu} />
      <SplitButton label="Log now" variant="tonal" items={menu} />
      <SplitButton label="Log now" variant="outlined" items={menu} size="m" />
      <SplitButton label="Disabled" disabled items={menu} />
    </div>
  </Section>

  <Section title="Chips" note="Assist, filter, input (removable) and suggestion. Selected filters gain a check and a rounder shape.">
    <div class="g-grid">
      <Chip kind="assist" icon="add_task">Add note</Chip>
      <Chip kind="assist" icon="calendar_month" elevated>Schedule</Chip>
      <Chip kind="suggestion">Drink water</Chip>
      <Chip kind="suggestion">Stretch</Chip>
      <Chip kind="assist" disabled>Disabled</Chip>
    </div>
    <div class="g-grid" role="group" aria-label="Range">
      <Chip kind="filter" bind:selected={filters.week}>Week</Chip>
      <Chip kind="filter" bind:selected={filters.month}>Month</Chip>
      <Chip kind="filter" bind:selected={filters.year} icon="star">Year</Chip>
      <Chip kind="filter" bind:selected={filters.all} disabled>All</Chip>
    </div>
    <div class="g-grid">
      {#each tags as t (t)}
        <Chip kind="input" onremove={() => (tags = tags.filter((x) => x !== t))} removeLabel={`Remove ${t}`}>{t}</Chip>
      {/each}
      {#if tags.length === 0}<Button variant="text" size="xs" onclick={() => (tags = ['Morning', 'Reading', 'Walk'])}>Restore</Button>{/if}
    </div>
  </Section>

  <Section title="Badge" note="Dot and count. Tertiary by default: badges inform, they never alarm.">
    <div class="g-grid">
      <Badge /><Badge value={3} /><Badge value={128} /><Badge value="new" tone="primary" /><Badge value={7} tone="secondary" />
    </div>
  </Section>
</div>

<style>
  .fabbox { display: flex; justify-content: flex-end; min-height: 280px; padding: 16px; border-radius: 28px; background: var(--md-sys-color-surface-container-low); align-items: flex-end; }
</style>
