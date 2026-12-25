<script lang="ts">
  import { Checkbox, Radio, SegmentedControl, Slider, Switch } from '../../src';
  import Section from '../Section.svelte';

  let c = $state({ a: true, b: false, i: true });
  let group = $state('daily');
  let sw = $state({ a: true, b: false });
  let v = $state({ xs: 30, s: 55, m: 40, l: 70, xl: 25 });
  let steps = $state(3);
  let seg = $state('light');
</script>

<div class="g-page">
  <Section title="Switch" note="Expressive thumb: 16 px off, 24 px on, 28 px while pressed, springs on the fast spatial token. Icons inside the thumb are optional.">
    <div class="g-grid">
      <Switch label="On" bind:checked={sw.a} /><Switch label="Off" bind:checked={sw.b} /><Switch label="No icons" icons={false} bind:checked={sw.a} />
      <Switch label="Disabled on" checked disabled /><Switch label="Disabled off" disabled />
      <Switch label="Hover" force="hover" /><Switch label="Focus" force="focus" checked /><Switch label="Pressed" force="pressed" />
    </div>
  </Section>

  <Section title="Checkbox" note="The tick draws with a stroke animation, the box rounds when checked. Indeterminate supported.">
    <div class="g-grid">
      <Checkbox bind:checked={c.a}>Drink water</Checkbox>
      <Checkbox bind:checked={c.b}>Stretch</Checkbox>
      <Checkbox bind:indeterminate={c.i} bind:checked={c.b}>Partially</Checkbox>
      <Checkbox disabled checked>Disabled</Checkbox>
      <Checkbox force="hover" label="Hover" /><Checkbox force="focus" label="Focus" checked />
    </div>
  </Section>

  <Section title="Radio" note="One choice. The dot springs in; arrow keys move within the group (native radios).">
    <div class="g-grid" role="radiogroup" aria-label="Schedule">
      <Radio name="sch" value="daily" bind:group>Every day</Radio>
      <Radio name="sch" value="weekdays" bind:group>Weekdays</Radio>
      <Radio name="sch" value="weekly" bind:group>3 per week</Radio>
      <Radio name="sch" value="x" disabled bind:group>Disabled</Radio>
    </div>
  </Section>

  <Section title="Slider" note="Five sizes (16, 24, 40, 56, 96 dp tracks). Drag, click or use arrows, Home, End, Page keys. The value bubble shows while dragging or focused.">
    <div class="sliders">
      {#each ['xs', 's', 'm', 'l', 'xl'] as s}
        <div class="srow"><span class="g-cap">{s}</span><Slider size={s as 'xs'} label={`Size ${s}`} bind:value={v[s as 'xs']} /></div>
      {/each}
      <div class="srow"><span class="g-cap">steps</span><Slider size="m" label="Steps" min={0} max={6} step={1} ticks bind:value={steps} /></div>
      <div class="srow"><span class="g-cap">focus</span><Slider size="s" label="Focus state" force="focus" value={60} /></div>
      <div class="srow"><span class="g-cap">disabled</span><Slider size="s" label="Disabled" disabled value={40} /></div>
    </div>
  </Section>

  <Section title="Segmented control">
    <SegmentedControl label="Theme" bind:value={seg} items={[{ value: 'light', label: 'Light', icon: 'light_mode' }, { value: 'dark', label: 'Dark', icon: 'dark_mode' }, { value: 'auto', label: 'Auto' }]} />
  </Section>
</div>

<style>
  .sliders { display: grid; gap: 14px; max-width: 520px; }
  .srow { display: grid; grid-template-columns: 56px 1fr; align-items: center; gap: 12px; }
</style>
