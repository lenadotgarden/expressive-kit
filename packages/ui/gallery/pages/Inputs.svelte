<script lang="ts">
  import { Button, DatePicker, ListItem, SearchBar, SearchView, TextField, TimePicker } from '../../src';
  import Section from '../Section.svelte';

  let name = $state('Morning pages');
  let empty = $state('');
  let bad = $state('ab');
  let bio = $state('');
  let pw = $state('');
  let show = $state(false);
  let q = $state('');
  let q2 = $state('');
  let viewOpen = $state(false);
  let origin = $state<HTMLElement | null>(null);
  let date = $state('');
  let time = $state('07:30');
  const results = ['Drink water', 'Stretch', 'Read 10 pages', 'Walk the dog', 'Call Mum'];
  const hits = $derived(results.filter((r) => r.toLowerCase().includes(q2.toLowerCase())));
</script>

<div class="g-page">
  <Section title="Text field" note="Filled and outlined. The label floats on the fast spatial spring; error swaps in the supporting text and an icon (validation only, never a failed goal).">
    <div class="fields">
      <TextField label="Item name" bind:value={name} supporting="Shown on Today" />
      <TextField label="Item name" variant="outlined" bind:value={empty} supporting="Short and friendly" />
      <TextField label="Minimum version" leadingIcon="spa" trailingIcon="close" trailingLabel="Clear" ontrailing={() => (empty = '')} bind:value={empty} placeholder="2 minutes of stretching" />
      <TextField label="Name" variant="outlined" error="At least 3 characters" bind:value={bad} leadingIcon="edit" />
      <TextField label="Price" prefixText="EUR" suffixText="/ pack" variant="outlined" inputmode="decimal" value="4.50" />
      <TextField label="Password" type={show ? 'text' : 'password'} trailingIcon={show ? 'visibility_off' : 'visibility'} trailingLabel="Show password" ontrailing={() => (show = !show)} bind:value={pw} />
      <TextField label="Note" multiline rows={3} maxlength={120} variant="outlined" bind:value={bio} supporting="Why does this matter to you?" />
      <TextField label="Hover" force="hover" value="Forced hover" />
      <TextField label="Focus" force="focus" value="Forced focus" />
      <TextField label="Disabled" disabled value="Not editable" />
    </div>
  </Section>

  <Section title="Search" note="The bar types in place; the opener variant grows into a full-screen search view from its own box (container transform).">
    <div class="fields">
      <SearchBar bind:value={q} placeholder="Search items" />
      <SearchBar opener value={q2} placeholder="Open search view" onopen={(el) => { origin = el; viewOpen = true; }} />
    </div>
    <SearchView bind:open={viewOpen} bind:value={q2} {origin} placeholder="Search items">
      {#each hits as h}<ListItem headline={h} supporting="Item" leadingIcon="history" onclick={() => { q2 = h; viewOpen = false; }} />{/each}
      {#if hits.length === 0}<p class="g-cap" style="padding:24px">Nothing found.</p>{/if}
    </SearchView>
  </Section>

  <Section title="Date picker" note="Month grid with full keyboard support: arrows, Home/End, Page Up/Down (Shift for years). Selected day morphs to a rounded square.">
    <div class="g-grid" style="align-items:flex-start">
      <DatePicker bind:value={date} />
      <div class="g-col"><span class="g-cap">value: {date || 'none'}</span><Button variant="text" size="s" onclick={() => (date = '')}>Clear</Button></div>
    </div>
  </Section>

  <Section title="Time picker" note="Simple picker: big hour and minute fields, then a grid to choose from (24 h, 5 min steps). 12 h variant with AM/PM below.">
    <div class="g-grid" style="align-items:flex-start">
      <TimePicker bind:value={time} />
      <TimePicker value="18:05" use24h={false} />
    </div>
  </Section>
</div>

<style>
  .fields { display: grid; gap: 16px; max-width: 480px; }
</style>
