<template>
  <AppIsland
    icon="$fileDocument"
    :title="$t('settings.diagnostic.title')"
    card-class="mb-0 flex h-full flex-col"
    content-class="flex flex-1 flex-col gap-3"
  >
    <p class="text-sm leading-relaxed text-ink-2" :lang="currentLocale">
      {{ $t('settings.diagnostic.description') }}
    </p>

    <div
      v-if="feedbackMessage"
      :class="[
        'text-[0.8125rem] font-medium leading-snug',
        isError ? 'text-danger' : 'text-accent-green',
      ]"
    >
      {{ feedbackMessage }}
    </div>

    <div class="mt-auto flex flex-wrap justify-end gap-2 pt-2">
      <UiButton
        variant="outline"
        size="sm"
        prepend-icon="$folderOpen"
        :lang="currentLocale"
        :loading="isOpeningLog"
        @click="openLogFolder"
      >
        {{ $t('settings.diagnostic.openLogFolder') }}
      </UiButton>

      <UiButton
        variant="outline"
        size="sm"
        :prepend-icon="copied ? '$check' : '$contentCopy'"
        :lang="currentLocale"
        :loading="isCopying"
        @click="copyDiagnosticInfo"
      >
        {{ copied ? $t('settings.diagnostic.copied') : $t('settings.diagnostic.copyInfo') }}
      </UiButton>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import AppIsland from '../common/AppIsland.vue';
import { UiButton } from '@/components/ui';

defineProps<{
  currentLocale: string;
}>();

const { t } = useI18n();
const isCopying = ref(false);
const copied = ref(false);
const isOpeningLog = ref(false);
const feedbackMessage = ref('');
const isError = ref(false);
let feedbackTimer: ReturnType<typeof setTimeout> | null = null;
let copiedTimer: ReturnType<typeof setTimeout> | null = null;

const showFeedback = (msg: string, error = false): void => {
  if (feedbackTimer) clearTimeout(feedbackTimer);
  feedbackMessage.value = msg;
  isError.value = error;
  feedbackTimer = setTimeout(() => {
    feedbackMessage.value = '';
    feedbackTimer = null;
  }, 3500);
};

const copyDiagnosticInfo = async (): Promise<void> => {
  try {
    isCopying.value = true;
    const info = await window.electronAPI?.system?.getDiagnosticInfo?.();
    if (info) {
      await navigator.clipboard.writeText(info);
      copied.value = true;
      showFeedback(t('settings.diagnostic.copySuccess'));
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => {
        copied.value = false;
        copiedTimer = null;
      }, 2000);
    } else {
      showFeedback(t('settings.diagnostic.copyFailed'), true);
    }
  } catch {
    showFeedback(t('settings.diagnostic.copyFailed'), true);
  } finally {
    isCopying.value = false;
  }
};

const openLogFolder = async (): Promise<void> => {
  try {
    isOpeningLog.value = true;
    await window.electronAPI?.system?.openLogFolder?.();
  } catch (err) {
    showFeedback(err instanceof Error ? err.message : String(err), true);
  } finally {
    isOpeningLog.value = false;
  }
};

onBeforeUnmount(() => {
  if (feedbackTimer) clearTimeout(feedbackTimer);
  if (copiedTimer) clearTimeout(copiedTimer);
});
</script>
