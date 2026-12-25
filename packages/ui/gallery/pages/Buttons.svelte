<script lang="ts">
  import { Button, ButtonGroup, IconButton, SIZES, SegmentedControl, type ControlSize } from '../../src';
  import Section from '../Section.svelte';

  const VARIANTS = ['filled', 'tonal', 'elevated', 'outlined', 'text'] as const;
  const STATES = [
    ['rest', {}],
    ['hover', { force: 'hover' }],
    ['focus', { force: 'focus' }],
    ['pressed', { force: 'pressed' }],
    ['disabled', { disabled: true }],
    ['loading', { loading: true }],
  ] as const;
  const IVARIANTS = ['standard', 'filled', 'tonal', 'outlined'] as const;

  let shape = $state<'round' | 'square'>('round');
  let tog = $state({ filled: false, tonal: true, elevated: false, outlined: true, text: false });
  let mode = $state('week');
  let multi = $state<string[]>(['mon', 'wed']);
  let iconSel = $state(false);
  let sz = $state<ControlSize>('m');
</script>

<div class="g-page">
  <Section title="Button: variants and shapes" note="Five variants, round or square resting shape. Press any of them: the corners morph to the pressed shape with the fast spatial spring. Toggle buttons swap round and square when selected.">
    <div class="g-grid">
      <SegmentedControl label="Shape" size="xs" bind:value={shape as string} items={[{ value: 'round', label: 'Round' }, { value: 'square', label: 'Square' }]} />
    </div>
    <div class="g-grid">
      {#each VARIANTS as v}
        <Button variant={v} {shape} icon="add">{v}</Button>
      {/each}
    </div>
    <div class="g-grid">
      {#each VARIANTS as v}
        <Button variant={v} {shape} toggle bind:selected={tog[v]}>toggle {v}</Button>
      {/each}
    </div>
  </Section>

  <Section title="Button: five sizes" note="XS 32, S 40, M 56, L 96, XL 136 dp. Controls under 48 px keep a 48 px touch target.">
    <div class="g-grid sizes">
      {#each SIZES as s}
        <div class="g-col"><Button size={s} icon="add" {shape}>{s.toUpperCase()}</Button></div>
      {/each}
    </div>
    <div class="g-grid sizes">
      {#each SIZES as s}
        <Button size={s} variant="tonal" shape="square" trailingIcon="arrow_forward">Next</Button>
      {/each}
    </div>
  </Section>

  <Section title="Button: states" note="Forced with data-force so every state is visible side by side. Disabled is neutral, never red.">
    <div class="states">
      {#each VARIANTS as v}
        <div class="srow">
          <span class="g-cap vname">{v}</span>
          {#each STATES as [name, props]}
            <div class="g-col"><Button variant={v} icon="favorite" {...props}>{name}</Button></div>
          {/each}
        </div>
      {/each}
    </div>
  </Section>

  <Section title="Icon button" note="Same sizes and shape rules. Toggle swaps the icon and animates FILL 0 to 1; label is required (aria-label).">
    <div class="g-grid">
      {#each IVARIANTS as v}
        <IconButton variant={v} icon="favorite" label="Favourite" toggle bind:selected={iconSel} />
      {/each}
      {#each IVARIANTS as v}
        <IconButton variant={v} icon="settings" label="Settings" shape="square" size="m" />
      {/each}
    </div>
    <div class="g-grid">
      {#each SIZES as s}<IconButton variant="filled" size={s} icon="add" label="Add" />{/each}
    </div>
    <div class="g-grid">
      {#each STATES.slice(0, 5) as [name, props]}
        <div class="g-col"><IconButton variant="tonal" icon="star" label={name} {...props} /><span class="g-cap">{name}</span></div>
      {/each}
    </div>
  </Section>

  <Section title="Button group" note="Standard groups nudge neighbours while one is pressed. Connected groups share inner corners and select by morphing to a pill.">
    <ButtonGroup label="Standard group" size="m">
      <Button variant="tonal" size="m" icon="undo">Undo</Button>
      <Button variant="tonal" size="m" icon="history">History</Button>
      <Button variant="tonal" size="m" icon="share">Share</Button>
    </ButtonGroup>
    <SegmentedControl label="Range" bind:value={mode} items={[{ value: 'day', label: 'Day' }, { value: 'week', label: 'Week' }, { value: 'month', label: 'Month' }, { value: 'year', label: 'Year' }]} />
    <SegmentedControl label="Weekdays" multiple size="m" variant="outlined" bind:value={multi} items={[{ value: 'mon', label: 'M' }, { value: 'tue', label: 'T' }, { value: 'wed', label: 'W' }, { value: 'thu', label: 'T2' }, { value: 'fri', label: 'F' }]} />
    <ButtonGroup connected label="Icon group" size="m">
      <IconButton variant="tonal" size="m" icon="view_list" label="List" toggle />
      <IconButton variant="tonal" size="m" icon="grid_view" label="Grid" toggle selected />
      <IconButton variant="tonal" size="m" icon="calendar_month" label="Calendar" toggle />
    </ButtonGroup>
  </Section>
</div>

<style>
  .sizes { align-items: end; }
  .states { display: grid; gap: 12px; overflow-x: auto; padding-bottom: 8px; }
  .srow { display: flex; align-items: center; gap: 14px; }
  .srow > :global(*) { flex: none; }
  .vname { width: 64px; flex: none; }
</style>
