<script lang="ts">
  import { Avatar, Button, Card, Divider, EmptyState, Icon, ListItem, Skeleton, SHAPE_NAMES, toast } from '../../src';
  import Section from '../Section.svelte';

  let items = $state([
    { id: 1, t: 'Drink water', s: '2 of 8 glasses', done: false },
    { id: 2, t: 'Stretch for 5 minutes', s: 'Tiny version counts', done: false },
    { id: 3, t: 'Read 10 pages', s: '12 days in a row', done: false },
    { id: 4, t: 'Walk outside', s: 'Rest day is fine too', done: false },
  ]);
  let picked = $state(2);
  const complete = (id: number) => {
    const it = items.find((x) => x.id === id);
    if (!it) return;
    items = items.filter((x) => x.id !== id);
    toast({ message: `${it.t} done`, actionLabel: 'Undo', onaction: () => (items = [...items, it].sort((a, b) => a.id - b.id)) });
  };
  const skip = (id: number) => {
    const it = items.find((x) => x.id === id);
    toast(`${it?.t} skipped for today`);
  };
</script>

<div class="g-page">
  <Section title="Card" note="Elevated, filled and outlined. Interactive cards are one button; pressing morphs the corner and scales on the fast spatial spring.">
    <div class="cards">
      <Card variant="elevated"><b class="type-title-medium-emph">Elevated</b><p class="type-body-medium">Soft shadow, low container.</p></Card>
      <Card variant="filled"><b class="type-title-medium-emph">Filled</b><p class="type-body-medium">Highest surface container.</p></Card>
      <Card variant="outlined"><b class="type-title-medium-emph">Outlined</b><p class="type-body-medium">Outline variant border.</p></Card>
      <Card variant="filled" interactive onclick={() => toast('Card pressed')}><b class="type-title-medium-emph">Interactive</b><p class="type-body-medium">Press me.</p></Card>
      <Card variant="elevated" interactive force="pressed"><b class="type-title-medium-emph">Pressed</b><p class="type-body-medium">Forced state.</p></Card>
      <Card variant="filled" interactive selected><b class="type-title-medium-emph">Selected</b><p class="type-body-medium">Secondary container.</p></Card>
    </div>
  </Section>

  <Section title="List item" note="Swipe right to complete, left to skip (pointer or touch); Alt + arrow keys do the same from the keyboard. The row moves with the individual translate property, the action icon pops with scale, and release springs back with the gesture velocity.">
    <div class="list">
      {#each items as it (it.id)}
        <ListItem
          headline={it.t}
          supporting={it.s}
          leadingIcon={it.id % 2 ? 'task_alt' : 'spa'}
          leadingShape={['Cookie9Sided', 'Sunny', 'Clover4Leaf', 'Pentagon'][it.id - 1] as 'Sunny'}
          trailingText={it.id === 3 ? '12 d' : undefined}
          startAction={{ icon: 'check', label: 'Done', tone: 'primary', onaction: () => complete(it.id) }}
          endAction={{ icon: 'skip_next', label: 'Skip', tone: 'secondary', onaction: () => skip(it.id) }}
          onclick={() => toast(it.t)}
        />
      {/each}
      {#if items.length === 0}<p class="g-cap" style="padding:12px 16px">All done for now. Undo from the snackbar.</p>{/if}
    </div>
    <div class="list">
      {#each [1, 2, 3] as n}
        <ListItem headline="Selectable {n}" supporting="Two-line supporting text" selected={picked === n} onclick={() => (picked = n)} leadingIcon="favorite" leadingShape="Circle" />
      {/each}
      <ListItem headline="Overline, three lines" overline="Perso" supporting="Longer supporting text that wraps onto a second line on narrow screens to check the layout." />
    </div>
  </Section>

  <Section title="Avatar, divider, skeleton">
    <div class="g-grid">
      <Avatar name="Lena LP" size={48} />
      {#each ['Cookie9Sided', 'Sunny', 'Clover4Leaf', 'Pentagon', 'Heart', 'Flower'] as s}
        <Avatar name="L" shape={s as 'Sunny'} size={56} bg="var(--md-sys-color-tertiary-container)" fg="var(--md-sys-color-on-tertiary-container)" />
      {/each}
      <Avatar icon="person" shape="SoftBurst" size={56} bg="var(--md-sys-color-secondary-container)" fg="var(--md-sys-color-on-secondary-container)" />
    </div>
    <Divider />
    <div class="g-grid" style="align-items:flex-start">
      <div class="skel"><Skeleton variant="circle" /></div>
      <div class="skel grow"><Skeleton lines={3} /></div>
      <div class="skel grow"><Skeleton variant="rect" /></div>
    </div>
    <div class="g-cap">{SHAPE_NAMES.length} shapes available: {SHAPE_NAMES.slice(0, 8).join(', ')} ...</div>
  </Section>

  <Section title="Empty state" note="Slow rotating backdrop shape (60 s, static under reduced motion).">
    <Card variant="filled">
      <EmptyState title="Nothing yet" description="Pick something small. A tiny version counts as much as the full one." icon="spa">
        {#snippet actions()}<Button icon="add">New item</Button><Button variant="text">Browse templates</Button>{/snippet}
      </EmptyState>
    </Card>
  </Section>
  <span hidden><Icon name="check" /></span>
</div>

<style>
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 12px; }
  .cards p { margin-top: 4px; color: var(--md-sys-color-on-surface-variant); }
  .cards :global([data-selected] p) { color: inherit; }
  .list { display: grid; gap: 4px; max-width: 560px; border-radius: 20px; background: var(--md-sys-color-surface); }
  .skel { width: 48px; }
  .skel.grow { flex: 1 1 200px; width: auto; }
</style>
