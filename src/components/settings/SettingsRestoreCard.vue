<template>
  <AppIsland
    card-class="mb-0"
    icon="$backupRestore"
    :title="$t('settings.restore.policiesTitle')"
    :subtitle="$t('settings.restore.subtitle')"
  >
    <template #header-extra>
      <UiTooltip :text="$t('settings.restore.resetDefaults')" side="left">
        <UiButton
          variant="ghost"
          size="xs"
          icon-only
          icon="$restore"
          :lang="currentLocale"
          :disabled="isRestoreDefault"
          :aria-label="$t('settings.restore.resetDefaults')"
          @click="resetDefaults"
        />
      </UiTooltip>
    </template>

    <section class="space-y-2.5">
      <h3 class="text-sm font-semibold text-ink" :lang="currentLocale">
        {{ $t('settings.restore.skinConflict') }}
      </h3>
      <UiRadioGroup
        v-model="skinConflictPolicy"
        variant="cards"
        :options="skinConflictOptions"
        :aria-label="$t('settings.restore.skinConflict')"
      />
    </section>

    <div class="my-5 h-px bg-border-subtle" />

    <section class="space-y-1.5">
      <UiSwitch
        v-model="smartScoreMerge"
        :label="$t('settings.restore.scoreMerge')"
        :description="scoreMergeHelpText"
      />
    </section>

    <div class="my-5 h-px bg-border-subtle" />

    <section class="space-y-2.5">
      <h3 class="text-sm font-semibold text-ink" :lang="currentLocale">
        {{ $t('settings.restore.collectionMerge') }}
      </h3>
      <UiRadioGroup
        v-model="collectionMergeMode"
        variant="cards"
        :options="collectionMergeOptions"
        :aria-label="$t('settings.restore.collectionMerge')"
      />
    </section>
  </AppIsland>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import AppIsland from '../common/AppIsland.vue';
import { UiButton, UiRadioGroup, UiSwitch, UiTooltip } from '@/components/ui';
import { useRestoreSettings } from '@/composables/useRestoreSettings';

defineProps<{
  currentLocale: string;
}>();

const { t } = useI18n();

const {
  skinConflictPolicy,
  smartScoreMerge,
  collectionMergeMode,
  isRestoreDefault,
  resetDefaults,
} = useRestoreSettings();

const skinConflictOptions = computed(() => [
  { value: 'skip', label: t('settings.restore.skinConflictSkip') },
  { value: 'overwrite', label: t('settings.restore.skinConflictOverwrite') },
]);

const collectionMergeOptions = computed(() => [
  { value: 'union', label: t('settings.restore.collectionMergeUnion') },
  { value: 'source_only', label: t('settings.restore.collectionMergeSourceOnly') },
  { value: 'target_override', label: t('settings.restore.collectionMergeTargetOverride') },
]);

const scoreMergeHelpText = computed(() =>
  smartScoreMerge.value
    ? t('settings.restore.scoreMergeHelpOn')
    : t('settings.restore.scoreMergeHelpOff'),
);
</script>
