<script lang="ts">
  import { uiLabels } from '../labels.svelte';
  import { pad } from '../calendar';
  import { haptics } from '../haptics';

  interface Props {
    /** HH:MM, 24 h. */
    value?: string;
    minuteStep?: 1 | 5 | 10 | 15;
    use24h?: boolean;
    label?: string;
    onchange?: (v: string) => void;
    class?: string;
  }
  let { value = $bindable('08:00'), minuteStep = 5, use24h = true, label, onchange, class: cls = '' }: Props = $props();

  const parts = $derived(/^(\d{1,2}):(\d{2})$/.exec(value) ? value.split(':').map(Number) : [8, 0]);
  const hh = $derived(parts[0]!);
  const mm = $derived(parts[1]!);
  let mode = $state<'hour' | 'minute'>('hour');
  const hours = $derived(use24h ? Array.from({ length: 24 }, (_, i) => i) : Array.from({ length: 12 }, (_, i) => (i === 0 ? 12 : i)));
  const minutes = $derived(Array.from({ length: Math.floor(60 / minuteStep) }, (_, i) => i * minuteStep));
  const pm = $derived(hh >= 12);
  const shownHour = $derived(use24h ? hh : hh % 12 === 0 ? 12 : hh % 12);

  function set(h: number, m: number) {
    value = `${pad(h)}:${pad(m)}`;
    haptics.tick();
    onchange?.(value);
  }
  function pickHour(h: number) {
    const base = use24h ? h : (h % 12) + (pm ? 12 : 0);
    set(base, mm);
    mode = 'minute';
  }
  function setPm(next: boolean) {
    if (next !== pm) set((hh + 12) % 24, mm);
  }
  function grid(e: KeyboardEvent, count: number, cols: number) {
    const keys: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols };
    const d = keys[e.key];
    if (d === undefined) return;
    e.preventDefault();
    const list = Array.from((e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('button'));
    const i = list.indexOf(document.activeElement as HTMLElement);
    list[(i + d + count) % count]?.focus();
  }
</script>

<div class="tp {cls}" role="group" aria-label={label ?? uiLabels.chooseTime}>
  <div class="display" aria-live="polite">
    <button type="button" class="seg" class:on={mode === 'hour'} aria-pressed={mode === 'hour'} onclick={() => (mode = 'hour')}>{pad(shownHour)}<span class="sr-only"> hours</span></button>
    <span class="colon" aria-hidden="true">:</span>
    <button type="button" class="seg" class:on={mode === 'minute'} aria-pressed={mode === 'minute'} onclick={() => (mode = 'minute')}>{pad(mm)}<span class="sr-only"> minutes</span></button>
    {#if !use24h}
      <div class="ampm" role="group" aria-label={uiLabels.ampm}>
        <button type="button" class:on={!pm} aria-pressed={!pm} onclick={() => setPm(false)}>AM</button>
        <button type="button" class:on={pm} aria-pressed={pm} onclick={() => setPm(true)}>PM</button>
      </div>
    {/if}
  </div>
  {#if mode === 'hour'}
    <div class="cells hours" role="listbox" aria-label={uiLabels.hours} tabindex="-1" onkeydown={(e) => grid(e, hours.length, use24h ? 6 : 4)} data-cols={use24h ? 6 : 4}>
      {#each hours as h}
        <button type="button" role="option" class="cell" aria-selected={h === shownHour} tabindex={h === shownHour ? 0 : -1} onclick={() => pickHour(h)}>{pad(h)}</button>
      {/each}
    </div>
  {:else}
    <div class="cells mins" role="listbox" aria-label={uiLabels.minutes} tabindex="-1" onkeydown={(e) => grid(e, minutes.length, 4)} data-cols="4">
      {#each minutes as m}
        <button type="button" role="option" class="cell" aria-selected={m === mm} tabindex={m === mm ? 0 : -1} onclick={() => set(hh, m)}>{pad(m)}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .tp {
    width: min(100%, 328px);
    padding: 20px 16px 16px;
    border-radius: 28px;
    background: var(--md-sys-color-surface-container-high);
    display: grid;
    gap: 16px;
  }
  .display {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
  }
  .seg {
    min-width: 96px;
    height: 80px;
    border-radius: 16px;
    background: var(--md-sys-color-surface-container-highest);
    font-size: 56px;
    line-height: 64px;
    font-weight: 700;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    transition:
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  .seg.on {
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
    border-radius: 28px;
  }
  .colon {
    font-size: 56px;
    font-weight: 700;
  }
  .ampm {
    display: grid;
    margin-inline-start: 12px;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 12px;
    overflow: hidden;
  }
  .ampm button {
    width: 52px;
    height: 48px;
    font-size: 14px;
    font-weight: 700;
  }
  .ampm button.on {
    background: var(--md-sys-color-tertiary-container);
    color: var(--md-sys-color-on-tertiary-container);
  }
  .cells {
    display: grid;
    grid-template-columns: repeat(var(--cols, 6), 1fr);
    column-gap: 0;
    row-gap: 4px;
  }
  .cells[data-cols='6'] { --cols: 6; }
  .cells[data-cols='4'] { --cols: 4; }
  .cell {
    height: 48px;
    border-radius: 24px;
    font-size: 15px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    transition:
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);
  }
  @media (hover: hover) {
    .cell:hover {
      background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent);
    }
  }
  .cell[aria-selected='true'] {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
    border-radius: 16px;
  }
</style>
