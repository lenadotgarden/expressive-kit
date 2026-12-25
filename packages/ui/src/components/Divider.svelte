<script lang="ts">
  interface Props {
    vertical?: boolean;
    inset?: boolean;
    class?: string;
  }
  let { vertical = false, inset = false, class: cls = '' }: Props = $props();
</script>

<hr class="div {cls}" class:vertical class:inset aria-orientation={vertical ? 'vertical' : 'horizontal'} />

<style>
  .div {
    border: 0;
    margin: 0;
    background: var(--md-sys-color-outline-variant);
    height: 1px;
    width: 100%;
    flex: none;
  }
  .vertical {
    width: 1px;
    height: auto;
    align-self: stretch;
  }
  .inset {
    margin-inline-start: 16px;
    width: calc(100% - 16px);
  }
</style>
