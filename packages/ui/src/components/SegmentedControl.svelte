<script lang="ts">
  import type { IconName } from '../icons/names';
  import type { ControlSize } from '../tokens/shape';
  import Button from './Button.svelte';
  import ButtonGroup from './ButtonGroup.svelte';

  export interface Segment {
    value: string;
    label: string;
    icon?: IconName;
    disabled?: boolean;
  }
  interface Props {
    items: Segment[];
    /** Selected value (single) or values (multiple). */
    value?: string | string[];
    multiple?: boolean;
    size?: ControlSize;
    variant?: 'tonal' | 'outlined';
    label: string;
    class?: string;
  }
  let { items, value = $bindable(), multiple = false, size = 's', variant = 'tonal', label, class: cls = '' }: Props = $props();

  const isOn = (v: string) => (multiple ? Array.isArray(value) && value.includes(v) : value === v);
  function set(v: string, on: boolean) {
    if (multiple) {
      const cur = Array.isArray(value) ? value : [];
      value = on ? [...cur, v] : cur.filter((x) => x !== v);
    } else if (on) {
      value = v;
    }
  }
</script>

<ButtonGroup connected {size} {label} class={cls}>
  {#each items as it (it.value)}
    <Button
      toggle
      {variant}
      {size}
      icon={it.icon}
      disabled={it.disabled}
      bind:selected={() => isOn(it.value), (on) => set(it.value, on)}
    >
      {it.label}
    </Button>
  {/each}
</ButtonGroup>
