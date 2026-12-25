<script lang="ts">
  import { animateSpring } from '../motion/waapi';
  import { widthForDigits } from '../tokens/type';

  interface Props {
    value: number;
    /** Font size in px. */
    size?: number;
    /** Resting weight (100..1000). Digits swell to 900 while rolling. */
    weight?: number;
    /** Unit text after the number, e.g. "days". */
    unit?: string;
    /** Accessible description for the whole value (defaults to "value unit"). */
    label?: string;
    /**
     * Formats the value for display (money from minor units, grouping, a currency sign). Every character of the
     * result is shown and the characters that change roll. Without it the rounded non negative integer is shown.
     */
    formatter?: (value: number) => string;
    class?: string;
  }
  let { value, size = 72, weight = 700, unit, label, formatter, class: cls = '' }: Props = $props();

  const text = $derived(formatter ? formatter(value) : String(Math.max(0, Math.round(value))));
  let prevValue: number | undefined;
  const digits = $derived(text.split(''));
  const wdth = $derived(widthForDigits(text.length));
  let prev = '';
  let els: HTMLElement[] = $state([]);

  $effect(() => {
    const now = text;
    const was = prev;
    prev = now;
    const before = prevValue ?? value;
    prevValue = value;
    if (!was || was === now) return;
    const pad = was.padStart(now.length, ' ');
    const anims: Animation[] = [];
    let order = 0;
    now.split('').forEach((d, i) => {
      if (pad[i] === d) return;
      const el = els[i];
      if (!el) return;
      const up = formatter ? value >= before : Number(now) >= Number(was);
      const a = animateSpring(
        el,
        [
          { translate: `0 ${up ? 0.4 : -0.4}em`, opacity: 0, fontWeight: 300 },
          { opacity: 1, fontWeight: 900, offset: 0.4 },
          { translate: '0 0', opacity: 1, fontWeight: weight },
        ],
        'defaultSpatial',
        { delay: order++ * 30, flourish: true, fill: 'backwards' },
      );
      if (a) anims.push(a);
    });
    return () => {
      for (const a of anims) a.cancel();
    };
  });
</script>

<span class="nd {cls}" style:--nd-size="{size}px" style:--nd-wght={weight} style:--nd-wdth="{wdth}%">
  <span class="sr-only">{label ?? `${text}${unit ? ` ${unit}` : ''}`}</span>
  <span class="digits" aria-hidden="true">
    {#each digits as d, i (digits.length - i)}
      <span class="d" bind:this={els[i]}>{d}</span>
    {/each}
  </span>
  {#if unit}<span class="unit" aria-hidden="true">{unit}</span>{/if}
</span>

<style>
  .nd {
    position: relative;
    display: inline-flex;
    align-items: baseline;
    gap: 0.18em;
    font-size: var(--nd-size);
    line-height: 1;
    font-weight: var(--nd-wght);
    font-stretch: var(--nd-wdth);
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    color: inherit;
  }
  .digits {
    display: inline-flex;
  }
  .d {
    display: inline-block;
  }
  .digits {
    white-space: nowrap;
  }
  .unit {
    white-space: nowrap;
    overflow-wrap: normal;
    hyphens: manual;
    font-size: 0.28em;
    font-weight: 600;
    letter-spacing: 0.02em;
    font-stretch: 100%;
  }
</style>
