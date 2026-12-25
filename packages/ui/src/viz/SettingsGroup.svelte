<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import type { MaterialShapeName } from '../shapes/morph';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';

  interface Props {
    title: string;
    icon: IconName;
    shape?: MaterialShapeName;
    tone?: 'primary' | 'secondary' | 'tertiary';
    /** Short line under the title. */
    description?: string;
    id?: string;
    children: Snippet;
    class?: string;
  }
  let { title, icon, shape = 'Cookie9Sided', tone = 'primary', description, id, children, class: cls = '' }: Props = $props();
  const uid = $props.id();
</script>

<section class="sg {cls}" data-tone={tone} {id} aria-labelledby="sg-{uid}">
  <header>
    <span class="ico"><ShapeMorph from={shape} to={shape} mode="clip" size={44}><Icon name={icon} size={22} fill weight={600} /></ShapeMorph></span>
    <div class="tt">
      <h2 id="sg-{uid}" class="type-title-large-emph">{title}</h2>
      {#if description}<p class="type-body-small">{description}</p>{/if}
    </div>
  </header>
  <div class="body">{@render children()}</div>
</section>

<style>
  .sg {
    --sg-bg: var(--md-sys-color-primary);
    --sg-fg: var(--md-sys-color-on-primary);
    display: grid;
    gap: 12px;
    scroll-margin-top: 80px;
  }
  .sg[data-tone='secondary'] {
    --sg-bg: var(--md-sys-color-secondary);
    --sg-fg: var(--md-sys-color-on-secondary);
  }
  .sg[data-tone='tertiary'] {
    --sg-bg: var(--md-sys-color-tertiary);
    --sg-fg: var(--md-sys-color-on-tertiary);
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding-inline: 4px;
  }
  .ico {
    --shape-bg: var(--sg-bg);
    color: var(--sg-fg);
  }
  .tt h2,
  .tt p {
    margin: 0;
  }
  .tt p {
    color: var(--md-sys-color-on-surface-variant);
  }
  .body {
    display: grid;
    gap: 16px;
    padding: 16px;
    border-radius: 32px;
    background: var(--md-sys-color-surface-container);
  }
  .body > :global(.item) {
    margin-inline: -8px;
  }
</style>
