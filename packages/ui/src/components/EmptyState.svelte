<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';
  import type { MaterialShapeName } from '../shapes/morph';
  import ShapeMorph from '../shapes/ShapeMorph.svelte';

  interface Props {
    title: string;
    description?: string;
    icon?: IconName;
    /** Backdrop shape that turns slowly (60 s linear; static under reduced motion). */
    shape?: MaterialShapeName;
    actions?: Snippet;
    class?: string;
  }
  let { title, description, icon = 'auto_awesome', shape = 'Cookie12Sided', actions, class: cls = '' }: Props = $props();
</script>

<div class="es {cls}">
  <div class="art" aria-hidden="true">
    <span class="spin loop"><ShapeMorph from={shape} to={shape} size={176} /></span>
    <span class="glyph"><Icon name={icon} size={56} fill /></span>
  </div>
  <h2 class="type-headline-small-emph">{title}</h2>
  {#if description}<p class="type-body-large">{description}</p>{/if}
  {#if actions}<div class="act">{@render actions()}</div>{/if}
</div>

<style>
  .es {
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 32px 24px;
    text-align: center;
    max-width: 420px;
    margin-inline: auto;
  }
  .art {
    position: relative;
    display: grid;
    place-items: center;
    width: 176px;
    height: 176px;
    margin-bottom: 8px;
  }
  .spin {
    position: absolute;
    inset: 0;
    color: var(--md-sys-color-tertiary-container);
    animation: turn 60s linear infinite;
  }
  .glyph {
    position: relative;
    color: var(--md-sys-color-on-tertiary-container);
  }
  p {
    color: var(--md-sys-color-on-surface-variant);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    justify-content: center;
    margin-top: 8px;
  }
  @keyframes turn {
    to {
      rotate: 360deg;
    }
  }
</style>
