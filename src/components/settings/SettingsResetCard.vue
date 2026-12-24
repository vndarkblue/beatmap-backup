<template>
  <AppIsland
    icon="$backupRestore"
    :title="$t('settings.reset.all')"
    card-class="mb-0 flex h-full flex-col"
    content-class="flex flex-1 flex-col gap-3"
  >
    <p class="text-sm leading-relaxed text-ink-2" :lang="currentLocale">
      {{ $t('settings.reset.warning') }}
    </p>

    <div v-if="resetFeedbackMessage" class="text-[0.8125rem] font-medium" :class="resetFeedbackClass">
      {{ resetFeedbackMessage }}
    </div>

    <UiAlert v-if="showResetAllConfirm" variant="warning" compact>
      <div class="space-y-1">
        <p class="font-medium text-warning" :lang="currentLocale">
          {{ $t('settings.reset.confirmWarning') }}
        </p>
        <p class="text-ink-2" :lang="currentLocale">
          {{ $t('settings.reset.holdHint') }}
        </p>
      </div>
    </UiAlert>

    <div class="mt-auto flex flex-wrap justify-end gap-2 pt-2">
      <UiButton
        v-if="showResetAllConfirm"
        variant="ghost"
        size="sm"
        :disabled="isResetting"
        :lang="currentLocale"
        @click="$emit('cancel-reset-all')"
      >
        {{ $t('settings.reset.cancel') }}
      </UiButton>

      <UiButton
        :variant="showResetAllConfirm ? 'danger' : 'danger-tonal'"
        size="sm"
        :style="confirmHoldStyle"
        :loading="isResetting"
        :disabled="isResetting"
        :lang="currentLocale"
        @click="$emit('request-reset-all')"
        @pointerdown.prevent="$emit('start-reset-all-hold')"
        @pointerup="$emit('cancel-reset-all-hold')"
        @pointerleave="$emit('cancel-reset-all-hold')"
        @pointercancel="$emit('cancel-reset-all-hold')"
      >
        {{ showResetAllConfirm ? $t('settings.reset.confirmAction') : $t('settings.reset.all') }}
      </UiButton>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import AppIsland from '../common/AppIsland.vue';
import { UiAlert, UiButton } from '@/components/ui';

defineProps<{
  currentLocale: string;
  resetFeedbackMessage?: string;
  resetFeedbackClass?: string;
  showResetAllConfirm?: boolean;
  isResetting?: boolean;
  confirmHoldStyle?: Record<string, string>;
}>();

defineEmits<{
  (e: 'cancel-reset-all'): void;
  (e: 'request-reset-all'): void;
  (e: 'start-reset-all-hold'): void;
  (e: 'cancel-reset-all-hold'): void;
}>();
</script>
