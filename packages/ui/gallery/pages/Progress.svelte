<script lang="ts">
  import { Button, LoadingIndicator, ProgressCircular, ProgressLinear, ShapeMorph, Slider } from '../../src';
  import Section from '../Section.svelte';

  let v = $state(0.62);
  let auto = $state(false);
  $effect(() => {
    if (!auto) return;
    const id = setInterval(() => (v = v >= 1 ? 0 : Math.min(1, v + 0.07)), 450);
    return () => clearInterval(id);
  });
  let on = $state(false);
</script>

<div class="g-page">
  <Section title="Linear progress" note="Flat and wavy (3 dp amplitude, 40 dp wavelength, one wavelength per second). Amplitude eases to zero at 95 % and below 10 %. Pauses offscreen; static under reduced motion.">
    <div class="ctl">
      <Slider label="Progress" size="s" min={0} max={1} step={0.01} bind:value={v} format={(x) => `${Math.round(x * 100)}%`} />
      <Button size="xs" variant="tonal" toggle bind:selected={auto}>Auto advance</Button>
    </div>
    <div class="stack">
      <ProgressLinear value={v} label="Flat" />
      <ProgressLinear value={v} wavy label="Wavy" />
      <ProgressLinear value={v} wavy large label="Wavy large" />
      <ProgressLinear indeterminate label="Indeterminate" />
      <ProgressLinear indeterminate wavy label="Indeterminate wavy" />
      <ProgressLinear value={0.98} wavy label="Nearly done" />
    </div>
  </Section>

  <Section title="Circular progress">
    <div class="g-grid">
      <ProgressCircular value={v} label="Flat" />
      <ProgressCircular value={v} wavy label="Wavy" />
      <ProgressCircular value={v} wavy size={48} label="Large wavy" />
      <ProgressCircular value={v} wavy size={96} label="XL wavy" />
      <ProgressCircular indeterminate label="Indeterminate" />
      <ProgressCircular indeterminate wavy size={48} label="Indeterminate wavy" />
    </div>
  </Section>

  <Section title="Loading indicator" note="Seven Material shapes morph every 650 ms (spring 0.6 / 200) while the whole thing turns once per 4.7 s.">
    <div class="g-grid">
      <LoadingIndicator size={32} label="Loading" />
      <LoadingIndicator size={48} label="Loading" />
      <LoadingIndicator size={48} contained label="Loading contained" />
      <LoadingIndicator size={96} contained label="Loading large" />
    </div>
  </Section>

  <Section title="Shape morph" note="Press to morph Circle to Cookie9Sided on the fast spatial spring (overshoot visible), again to return.">
    <div class="g-grid">
      <button class="mm" aria-pressed={on} aria-label="Toggle shape" onclick={() => (on = !on)}>
        <ShapeMorph from="Circle" to="Cookie9Sided" morphed={on} size={96} />
      </button>
      <button class="mm t" aria-pressed={on} aria-label="Toggle shape" onclick={() => (on = !on)}>
        <ShapeMorph from="Pill" to="Sunny" morphed={on} size={96} />
      </button>
      <button class="mm s" aria-pressed={on} aria-label="Toggle shape" onclick={() => (on = !on)}>
        <ShapeMorph from="Square" to="Heart" morphed={on} size={96} />
      </button>
    </div>
  </Section>
</div>

<style>
  .ctl { display: grid; gap: 8px; max-width: 420px; }
  .stack { display: grid; gap: 14px; max-width: 520px; }
  .mm { border-radius: 24px; color: var(--md-sys-color-primary); padding: 8px; }
  .mm.t { color: var(--md-sys-color-tertiary); }
  .mm.s { color: var(--md-sys-color-secondary); }
</style>
