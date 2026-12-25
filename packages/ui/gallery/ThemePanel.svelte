<script lang="ts">
  import { Slider, SegmentedControl, Switch, motion, theme, rethemeAnimated } from '../src';

  const SEEDS = ['#8e4ec6', '#e5484d', '#f08a24', '#2ea043', '#0e9f8e', '#3b6bff', '#e6428b', '#7a6a58'];
  let { rtl = $bindable(false) }: { rtl: boolean } = $props();
  let mode = $state<string>(theme.mode);
  let variant = $state<string>(theme.variant);
  let contrast = $state(String(theme.contrast));
  let scheme = $state<string>(motion.scheme);
  let reduce = $state<string>(motion.reduce);
  $effect(() => { theme.mode = mode as typeof theme.mode; });
  $effect(() => { theme.variant = variant as typeof theme.variant; });
  $effect(() => { theme.contrast = Number(contrast); });
  $effect(() => { motion.scheme = scheme as typeof motion.scheme; });
  $effect(() => { motion.reduce = reduce as typeof motion.reduce; });
  let speed = $state(motion.speed);
  $effect(() => { motion.setSpeed(speed); });
</script>

<div class="panel" data-testid="theme-panel">
  <div class="row">
    <span class="lbl type-label-large-emph">Seed</span>
    <div class="seeds" role="radiogroup" aria-label="Seed colour">
      {#each SEEDS as s}
        <button
          class="seed hit"
          role="radio"
          aria-checked={theme.seed === s}
          aria-label={`Seed ${s}`}
          style:--c={s}
          onclick={() => rethemeAnimated({ seed: s })}
        ></button>
      {/each}
      <label class="pick hit" aria-label="Custom seed colour">
        <input type="color" value={theme.seed} oninput={(e) => (theme.seed = e.currentTarget.value)} />
      </label>
    </div>
  </div>
  <div class="row">
    <span class="lbl type-label-large-emph">Mode</span>
    <SegmentedControl label="Colour mode" size="xs" bind:value={mode} items={[
      { value: 'light', label: 'Light', icon: 'light_mode' },
      { value: 'dark', label: 'Dark', icon: 'dark_mode' },
      { value: 'auto', label: 'Auto' },
    ]} />
  </div>
  <div class="row">
    <span class="lbl type-label-large-emph">Palette</span>
    <SegmentedControl label="Palette style" size="xs" bind:value={variant} items={[
      { value: 'vibrant', label: 'Vibrant' },
      { value: 'expressive', label: 'Expressive' },
      { value: 'tonalSpot', label: 'Tonal' },
      { value: 'monochrome', label: 'Mono' },
    ]} />
  </div>
  <div class="row">
    <span class="lbl type-label-large-emph">Contrast</span>
    <SegmentedControl label="Contrast" size="xs" bind:value={contrast} items={[
      { value: '0', label: 'Standard' },
      { value: '0.5', label: 'Medium' },
      { value: '1', label: 'High' },
    ]} />
  </div>
  <div class="row">
    <span class="lbl type-label-large-emph">Motion</span>
    <SegmentedControl label="Motion scheme" size="xs" bind:value={scheme} items={[
      { value: 'expressive', label: 'Expressive' },
      { value: 'standard', label: 'Standard' },
    ]} />
    <SegmentedControl label="Reduced motion" size="xs" bind:value={reduce} items={[
      { value: 'system', label: 'System' },
      { value: 'on', label: 'Reduced' },
      { value: 'off', label: 'Full' },
    ]} />
  </div>
  <div class="row">
    <span class="lbl type-label-large-emph">Speed</span>
    <div class="slide"><Slider label="Animation speed" size="s" min={0.25} max={2} step={0.25} bind:value={speed} format={(v) => `x${v}`} /></div>
  </div>
  <div class="row">
    <span class="lbl type-label-large-emph">RTL</span>
    <Switch label="Right to left" bind:checked={rtl} />
    <span class="lbl type-label-large-emph">Haptics</span>
    <Switch label="Haptics" bind:checked={motion.haptics} />
  </div>
</div>

<style>
  .panel { display: grid; gap: 12px; padding: 16px; border-radius: 24px; background: var(--md-sys-color-surface-container); }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; min-width: 0; }
  .lbl { min-width: 64px; color: var(--md-sys-color-on-surface-variant); font-size: 12px; letter-spacing: 0.5px; }
  .seeds { display: flex; flex-wrap: wrap; gap: 8px; }
  .seed { width: 32px; height: 32px; border-radius: 50%; background: var(--c); box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent); transition: border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing), scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing); }
  .seed[aria-checked='true'] { border-radius: 10px; scale: 1.12; box-shadow: 0 0 0 3px var(--md-sys-color-surface-container), 0 0 0 5px var(--c); }
  .pick { position: relative; width: 32px; height: 32px; border-radius: 50%; overflow: hidden; background: conic-gradient(red, yellow, lime, cyan, blue, magenta, red); }
  .pick input { position: absolute; inset: 0; opacity: 0; width: 100%; height: 100%; cursor: pointer; }
  .slide { width: min(100%, 260px); flex: 1 1 160px; }
</style>
