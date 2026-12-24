<template>
  <UiAlert
    variant="info"
    :title="$t('backup.replays.pinningBannerTitle')"
    class="mb-4"
  >
    {{ $t('backup.replays.pinningBanner', { count }) }}
  </UiAlert>
</template>

<script setup lang="ts">
import { UiAlert } from '@/components/ui';

defineProps<{
  count: number;
}>();
</script>
