<script lang="ts">
  import {
    BarChart,
    Button,
    Card,
    ColorSwatch,
    DotProgress,
    LogCalendar,
    SettingsGroup,
    Sparkline,
    StatTile,
    Switch,
  } from '../../src';
  import Section from '../Section.svelte';

  let month = $state('2026-12');
  let picked = $state('2026-12-10');
  let seed = $state('#8e4ec6');
  const series = [0, 55, 70, 40, 85, 65, 0, 95, 110, 70, 60, 130, 90, 75, 240, 85, 70, 55, 120, 95];
  let sw = $state(true);
</script>

<div class="g-page">
  <Section title="Bar charts and sparkline" note="Hand-built from CSS and SVG, themed, no layout animation (bars rise with clip-path).">
    <Card variant="filled"><BarChart label="Plain bars" bars={[{ value: 3, label: 'M' }, { value: 6, label: 'T', tone: 'active' }, { value: 2, label: 'W', tone: 'muted' }, { value: 5, label: 'T', tone: 'accent' }]} height={120} /></Card>
    <Card variant="filled"><Sparkline values={series} label="Series" /></Card>
  </Section>

  <Section title="Log calendar" note="Month grid: filled day = logged, ring = today, dashed ring = expected, tap a past day to act on it.">
    <Card variant="filled">
      <LogCalendar bind:month marks={['2026-12-03', '2026-12-10', '2026-12-16']} expected="2026-12-23" today="2026-12-19" onselect={(d) => (picked = d)} />
      <p class="type-body-small">Picked: {picked}</p>
    </Card>
  </Section>

  <Section title="Stat tiles and dots" note="StatTile has five tones and a decorative corner shape; numbers roll their digits. DotProgress shows a small n of m state.">
    <div class="g-grid">
      <StatTile tone="primary" icon="task_alt" label="Total" value={216} size={46} />
      <StatTile tone="secondary" icon="bolt" label="Best" value={46} unit="days" size={46} shape="Clover4Leaf" />
      <StatTile tone="tertiary" icon="timer" label="Longest" value={41} unit="days" size={46} shape="Flower" />
      <StatTile tone="surface" icon="bedtime" label="Rest" value={5} size={46} shape="Cookie6Sided" />
      <StatTile tone="inverse" icon="star" label="Inverse" value="12/30" size={36} />
    </div>
    <div class="g-row">
      <DotProgress value={1} total={3} label="1 of 3" size={18} />
      <DotProgress value={3} total={3} label="3 of 3" size={18} />
    </div>
  </Section>

  <Section title="Settings group" note="SettingsGroup is a titled, tinted group with a shape icon; ColorSwatch morphs circle to cookie when chosen and picks a readable check colour.">
    <SettingsGroup title="Appearance" icon="palette" shape="Flower" description="Live preview">
      <div class="g-row">
        {#each ['#8e4ec6', '#e0457b', '#f2704f', '#e8a317', '#2fb98a', '#1f7fbf'] as c (c)}
          <ColorSwatch hex={c} label={c} selected={seed === c} onclick={() => (seed = c)} />
        {/each}
      </div>
      <div class="g-row"><Switch label="Demo switch" bind:checked={sw} /><Button size="s">Action</Button></div>
    </SettingsGroup>
  </Section>
</div>

<style>
  .g-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 16px;
  }
</style>
