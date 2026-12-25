<script lang="ts">
  interface Props {
    variant?: 'text' | 'circle' | 'rect';
    width?: number | string;
    height?: number | string;
    lines?: number;
    class?: string;
  }
  let { variant = 'text', width, height, lines = 1, class: cls = '' }: Props = $props();
  const css = (v: number | string | undefined) => (typeof v === 'number' ? `${v}px` : v);
</script>

<!-- The shimmer steps at ~30 fps on purpose: cheaper, and still reads as motion (Mornye's trick). -->
<span class="sk {cls}" role="presentation" aria-hidden="true" data-variant={variant}>
  {#each Array.from({ length: variant === 'text' ? lines : 1 }) as _, i}
    <span class="bar loop" style:width={css(width) ?? (i === lines - 1 && lines > 1 ? '60%' : '100%')} style:height={css(height)}></span>
  {/each}
</span>

<style>
  .sk {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }
  .sk[data-variant='circle'] {
    width: auto;
  }
  .bar {
    --a: var(--md-sys-color-surface-container-high);
    --b: var(--md-sys-color-surface-container-highest);
    display: block;
    height: 14px;
    border-radius: 7px;
    background: linear-gradient(100deg, var(--a) 30%, var(--b) 50%, var(--a) 70%) 0 0 / 300% 100%;
    animation: shimmer 1.6s steps(48) infinite;
  }
  [data-variant='circle'] .bar {
    width: 40px;
    height: 40px;
    border-radius: 50%;
  }
  [data-variant='rect'] .bar {
    height: 96px;
    border-radius: 16px;
  }
  @keyframes shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: -100% 0;
    }
  }
</style>
