<template>
  <UiDialog
    :open="dialogVisible"
    :title="$t('download.recovery.title')"
    icon="$restoreAlert"
    icon-variant="pink"
    size="sm"
    persistent
    hide-close-button
    @update:open="dialogVisible = $event"
  >
    <div class="space-y-2.5 text-[13px] leading-relaxed" :lang="currentLocale">
      <p class="font-medium text-ink">
        {{
          $t('download.recovery.description', {
            total: recoveryState?.taskCount ?? 0,
          })
        }}
      </p>
      <p class="text-ink-2">
        {{ $t('download.recovery.hint') }}
      </p>
      <p class="text-ink-muted tabular-nums">
        {{
          $t('download.recovery.stats', {
            waiting: recoveryState?.waitingCount ?? 0,
            downloading: recoveryState?.downloadingCount ?? 0,
          })
        }}
      </p>

      <UiAlert v-if="showDiscardConfirm" variant="danger" compact class="mt-3">
        {{ $t('download.recovery.discardConfirm') }}
      </UiAlert>
    </div>

    <template #footer>
      <UiButton
        :variant="showDiscardConfirm ? 'danger-tonal' : 'ghost'"
        size="sm"
        :disabled="recoveryActionLoading"
        @click="$emit('discard')"
      >
        {{
          showDiscardConfirm
            ? $t('download.recovery.discardConfirmButton')
            : $t('download.recovery.discard')
        }}
      </UiButton>
      <UiButton
        variant="primary"
        size="sm"
        :loading="recoveryActionLoading"
        @click="$emit('resume')"
      >
        {{ $t('download.recovery.resume') }}
      </UiButton>
    </template>
  </UiDialog>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { UiAlert, UiButton, UiDialog } from '@/components/ui';
import type { RecoveryState } from '@/preload/electronApiTypes';

const props = defineProps<{
  modelValue: boolean;
  recoveryState: RecoveryState | null;
  showDiscardConfirm: boolean;
  recoveryActionLoading: boolean;
  currentLocale: string;
}>();

const emit = defineEmits<{
  (e: 'update:modelValue', val: boolean): void;
  (e: 'discard'): void;
  (e: 'resume'): void;
}>();

const dialogVisible = computed({
  get: () => props.modelValue,
  set: (val: boolean) => emit('update:modelValue', val),
});
</script>
