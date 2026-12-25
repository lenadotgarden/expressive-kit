<script lang="ts">
  interface Props {
    /** Omit for a 6 px dot. */
    value?: number | string;
    max?: number;
    tone?: 'primary' | 'tertiary' | 'secondary';
    label?: string;
    class?: string;
  }
  let { value, max = 99, tone = 'primary', label, class: cls = '' }: Props = $props();
  const text = $derived(typeof value === 'number' && value > max ? `${max}+` : value === undefined ? '' : String(value));
</script>

<span
  class="badge {cls}"
  class:dot={value === undefined}
  data-tone={tone}
  role={label || value !== undefined ? 'status' : undefined}
  aria-label={label}
  aria-hidden={label || value !== undefined ? undefined : 'true'}>{text}</span
>

<style>
  .badge {
    display: inline-grid;
    place-items: center;
    min-width: 16px;
    height: 16px;
    padding-inline: 4px;
    border-radius: 8px;
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
    font-size: 11px;
    line-height: 16px;
    font-weight: 700;
    letter-spacing: 0.5px;
    font-variant-numeric: tabular-nums;
  }
  .badge[data-tone='tertiary'] { background: var(--md-sys-color-tertiary); color: var(--md-sys-color-on-tertiary); }
  .badge[data-tone='secondary'] { background: var(--md-sys-color-secondary); color: var(--md-sys-color-on-secondary); }
  .dot {
    min-width: 6px;
    width: 6px;
    height: 6px;
    padding: 0;
    border-radius: 3px;
  }
</style>
