<script lang="ts">
  import type { Snippet } from 'svelte';
  import { tooltip } from '../overlay/tooltip';

  interface Props {
    text: string;
    delay?: number;
    class?: string;
    children: Snippet;
  }
  let { text, delay, class: cls = '', children }: Props = $props();
</script>

<!-- Wrap a focusable control. The tooltip is described by aria-describedby on this wrapper's control via the action. -->
<span class="tt {cls}" use:tooltip={{ text, delay }}>{@render children()}</span>

<style>
  .tt {
    display: inline-flex;
  }
</style>
