<script lang="ts">
  import { Button, EmptyState } from '@kit/ui';
  import { navigate } from '@kit/router';
</script>

<EmptyState icon="search" title="Nothing here">
  {#snippet actions()}<Button onclick={() => navigate('/', { replace: true })}>Home</Button>{/snippet}
</EmptyState>
