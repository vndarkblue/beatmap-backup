<template>
  <div
    v-if="active"
    class="mb-4 rounded-xl border border-border bg-panel-muted/35 p-4"
  >
    <div class="mb-2.5 flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <UiSpinner :size="18" class="shrink-0 text-accent-pink" />
        <span class="truncate text-sm font-bold text-ink">
          {{ stageText }}
        </span>
        <span
          v-if="!indeterminate && percent !== undefined && !canCancel"
          class="ml-1 text-[0.8125rem] font-bold text-accent-pink tabular-nums"
        >
          {{ Math.round(percent) }}%
        </span>
      </div>

      <div class="flex shrink-0 items-center gap-2">
        <span
          v-if="!indeterminate && percent !== undefined && canCancel"
          class="mr-1 text-[0.8125rem] font-bold text-accent-pink tabular-nums"
        >
          {{ Math.round(percent) }}%
        </span>
        <UiButton
          v-if="canCancel"
          variant="danger-tonal"
          size="xs"
          prepend-icon="$close"
          :loading="isCancelling"
          @click="$emit('cancel')"
        >
          {{ cancelLabel || $t('backup.skins.cancelExport') }}
        </UiButton>
      </div>
    </div>

    <UiProgressBar
      :model-value="indeterminate ? 0 : (percent ?? 0)"
      :indeterminate="indeterminate"
      striped
      size="md"
    />

    <p v-if="detailText" class="mt-2 truncate text-[0.8125rem] text-ink-muted">
      {{ detailText }}
    </p>
  </div>
</template>

<script setup lang="ts">
import { UiButton, UiProgressBar, UiSpinner } from '@/components/ui';

withDefaults(
  defineProps<{
    active: boolean;
    stageText: string;
    percent?: number;
    indeterminate?: boolean;
    detailText?: string;
    canCancel?: boolean;
    isCancelling?: boolean;
    cancelLabel?: string;
  }>(),
  {
    percent: undefined,
    indeterminate: false,
    detailText: '',
    canCancel: false,
    isCancelling: false,
    cancelLabel: '',
  },
);

defineEmits<{
  (e: 'cancel'): void;
}>();
</script>
