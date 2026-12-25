<script lang="ts">
  import { BottomSheet, Button, Dialog, IconButton, ListItem, Menu, SideSheet, toast, tooltip, Tooltip, type MenuItem } from '../../src';
  import Section from '../Section.svelte';

  let dlg = $state(false);
  let dlg2 = $state(false);
  let sheet = $state(false);
  let snap = $state(0);
  let side = $state(false);
  let menu = $state(false);
  let menu2 = $state(false);
  let menu3 = $state(false);
  let anchor = $state<HTMLElement | null>(null);
  let anchor2 = $state<HTMLElement | null>(null);
  let anchor3 = $state<HTMLElement | null>(null);
  let forceJs = $state(false);
  let picked = $state('week');
  const items: MenuItem[] = [
    { label: 'Edit', icon: 'edit', shortcut: 'E', onselect: () => toast('Edit') },
    { label: 'Duplicate', icon: 'content_copy', onselect: () => toast('Duplicate') },
    { label: 'Archive', icon: 'archive', divider: true, onselect: () => toast('Archived') },
    { label: 'Not available', icon: 'lock', disabled: true },
  ];
  const sel: MenuItem[] = ['day', 'week', 'month'].map((v) => ({ label: v[0]!.toUpperCase() + v.slice(1), selected: picked === v, onselect: () => (picked = v) }));
</script>

<div class="g-page">
  <Section title="Dialog" note="Native modal dialog: focus trap, Escape, backdrop click. Opens with the default spatial spring, closes with a fast fade.">
    <div class="g-grid">
      <Button variant="tonal" onclick={() => (dlg = true)}>Basic dialog</Button>
      <Button variant="tonal" onclick={() => (dlg2 = true)}>With icon</Button>
    </div>
    <Dialog bind:open={dlg} title="Archive this item?">
      Your history stays. You can bring it back any time from Archived.
      {#snippet actions()}<Button variant="text" onclick={() => (dlg = false)}>Cancel</Button><Button variant="text" onclick={() => { dlg = false; toast('Archived'); }}>Archive</Button>{/snippet}
    </Dialog>
    <Dialog bind:open={dlg2} title="Rest day" icon="bedtime">
      Rest counts. Taking today off keeps everything you have built.
      {#snippet actions()}<Button variant="text" onclick={() => (dlg2 = false)}>Not now</Button><Button onclick={() => (dlg2 = false)}>Take a rest</Button>{/snippet}
    </Dialog>
  </Section>

  <Section title="Bottom sheet" note="Drag the handle: it follows your finger, then settles on a snap point with the gesture velocity. Arrow up and down also work on the handle; dragging below the first snap dismisses.">
    <Button variant="tonal" onclick={() => (sheet = true)}>Open sheet (snap {snap})</Button>
    <BottomSheet bind:open={sheet} bind:snap title="Log with details" snaps={[0.42, 0.92]}>
      <div class="sheet-body">
        {#each Array.from({ length: 12 }) as _, i}<ListItem headline="Detail {i + 1}" supporting="Scrollable content" leadingIcon="edit" />{/each}
      </div>
    </BottomSheet>
  </Section>

  <Section title="Side sheet" note="Modal side sheet for wide screens, slides from the end edge (mirrors in RTL).">
    <Button variant="tonal" onclick={() => (side = true)}>Open side sheet</Button>
    <SideSheet bind:open={side} title="Filters">
      <p class="type-body-medium">Areas, schedules and status.</p>
      {#snippet actions()}<Button variant="text" onclick={() => (side = false)}>Reset</Button><Button onclick={() => (side = false)}>Apply</Button>{/snippet}
    </SideSheet>
  </Section>

  <Section title="Menu and popover" note="Uses CSS anchor positioning with try-fallbacks where supported and a JS positioner (flip + shift) everywhere else. Toggle to compare.">
    <div class="g-grid">
      <Button bind:selected={forceJs} toggle variant="outlined" size="xs">Force JS positioner</Button>
    </div>
    <div class="g-grid">
      <Button variant="tonal" icon="more_vert" onclick={() => (menu = !menu)} bind:ref={anchor} aria-haspopup="menu" aria-expanded={menu}>Menu</Button>
      <IconButton icon="more_vert" label="More actions" variant="tonal" onclick={() => (menu3 = !menu3)} bind:ref={anchor3} aria-haspopup="menu" aria-expanded={menu3} />
      <Button variant="outlined" trailingIcon="arrow_drop_down" onclick={() => (menu2 = !menu2)} bind:ref={anchor2} aria-haspopup="menu" aria-expanded={menu2}>Range: {picked}</Button>
    </div>
    <Menu bind:open={menu} {anchor} {items} positioning={forceJs ? 'js' : 'auto'} label="Actions" />
    <Menu bind:open={menu3} anchor={anchor3} {items} placement="bottom-end" positioning={forceJs ? 'js' : 'auto'} label="More actions" />
    <Menu bind:open={menu2} anchor={anchor2} items={sel} positioning={forceJs ? 'js' : 'auto'} label="Range" />
  </Section>

  <Section title="Tooltip" note="Hover (after 450 ms) or keyboard focus; Escape dismisses. Wired with aria-describedby.">
    <div class="g-grid">
      <Tooltip text="Add an item"><IconButton icon="add" label="Add" variant="filled" /></Tooltip>
      <Tooltip text="Share your progress"><IconButton icon="share" label="Share" variant="tonal" /></Tooltip>
      <button class="plain" use:tooltip={'Action version'}>Hover me</button>
    </div>
  </Section>

  <Section title="Snackbar" note="Queue of one-at-a-time messages, spring in, pause on hover and focus; actions keep Undo reachable for 10 s.">
    <div class="g-grid">
      <Button variant="tonal" onclick={() => toast('Saved')}>Simple</Button>
      <Button variant="tonal" onclick={() => toast({ message: 'Read 10 pages done', actionLabel: 'Undo', onaction: () => toast('Undone') })}>With action</Button>
      <Button variant="tonal" onclick={() => { toast('First'); toast('Second'); toast({ message: 'Third (closable)', closable: true }); }}>Queue of three</Button>
    </div>
  </Section>
</div>

<style>
  .sheet-body { display: grid; gap: 4px; }
  .plain { padding: 8px 14px; min-height: 48px; border-radius: 12px; background: var(--md-sys-color-surface-container); }
</style>
