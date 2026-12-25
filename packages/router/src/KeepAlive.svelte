<script lang="ts">
  // Keeps a top level screen mounted while another tab is on show. Hidden screens are not painted, cannot be
  // focused or read by assistive tech (`inert`), and their live queries stand still (see `live()`), so a tab
  // switch is a show/hide: no remount, no refetch, no flash.
  import type { Component } from 'svelte';
  import { setScreenActive } from './screen-active';
  import { router } from './router.svelte';

  let { name, component: Screen }: { name: string; component: Component } = $props();
  const active = $derived(router.poolActive === name);
  setScreenActive(() => active);
</script>

<div
  class="screen"
  hidden={!active}
  inert={!active}
  data-pooled={name}
  data-dir={active ? router.direction : undefined}
  data-motion={active ? router.motion : undefined}
>
  <Screen />
</div>

<style>
  /* A hidden tab is not `display: none`: that throws its layout tree away, and showing it again lays out and styles
     every row from scratch in one task (about 220 ms on a phone for a 28 item Today). `content-visibility: hidden`
     skips rendering the subtree the same way but keeps its layout, so a tab switch is cheap. It occupies no space
     (size containment, zero intrinsic size) and stays inert. `visibility: hidden` keeps it out of the accessibility
     tree, of hit testing and of every "is it visible" check (the boxes of a content-visibility subtree still exist);
     it costs nothing measurable on the way back (same layout cache). */
  .screen[hidden] {
    display: block;
    content-visibility: hidden;
    visibility: hidden;
    contain-intrinsic-size: 0 0;
  }
</style>
