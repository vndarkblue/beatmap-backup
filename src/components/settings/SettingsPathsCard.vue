<template>
  <AppIsland card-class="mb-0" icon="$folderOpen" :title="$t('settings.paths.title')">
    <template #header-extra>
      <UiTooltip :text="$t('settings.reset.general')" side="left">
        <UiButton
          variant="ghost"
          size="xs"
          icon-only
          icon="$restore"
          :lang="currentLocale"
          :disabled="isGeneralDefault || isResetting"
          :aria-label="$t('settings.reset.general')"
          @click="resetGeneralSettings"
        />
      </UiTooltip>
    </template>

    <AppForm>
      <PathField
        v-model="osuStablePath"
        mode="directory"
        :label="$t('settings.paths.osuStable')"
        :browse-title="$t('settings.paths.selectFolder')"
        :placeholder="osuStablePlaceholder"
        :rules="stableRules"
        @browse="selectOsuStablePath"
      />

      <PathField
        v-model="osuLazerPath"
        mode="directory"
        :label="$t('settings.paths.osuLazer')"
        :browse-title="$t('settings.paths.selectFolder')"
        :placeholder="osuLazerPlaceholder"
        :rules="lazerRules"
        @browse="selectOsuLazerPath"
      />

      <UiAlert
        v-if="showAutoDetectWarningInline"
        variant="warning"
        compact
      >
        {{ $t('settings.paths.autoDetectFailed') }}
      </UiAlert>
    </AppForm>

    <div class="my-5 h-px bg-border-subtle" />

    <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
      <div class="flex items-center gap-2 text-sm font-semibold text-ink">
        <AppIcon icon="$translate" :size="18" class="text-ink-muted" />
        <span>{{ $t('language.title') }}</span>
      </div>

      <UiSelect
        v-model="currentLocale"
        :items="localeOptions"
        :aria-label="$t('language.title')"
        class="w-full sm:max-w-[18rem]"
      >
        <template #selection="{ item }">
          <div v-if="item" class="flex min-w-0 items-center gap-2">
            <img
              :src="flagMap[String(item.raw.flagCode)]"
              class="flag-icon shrink-0"
              alt=""
              width="20"
              height="15"
            />
            <span class="truncate font-medium" :lang="String(item.value)">{{ item.label }}</span>
          </div>
        </template>

        <template #item="{ item }">
          <div class="flex min-w-0 items-center gap-2">
            <img
              :src="flagMap[String(item.raw.flagCode)]"
              class="flag-icon shrink-0"
              alt=""
              width="20"
              height="15"
            />
            <span class="truncate font-medium" :lang="String(item.value)">{{ item.label }}</span>
          </div>
        </template>
      </UiSelect>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import AppForm from '../common/AppForm.vue';
import AppIsland from '../common/AppIsland.vue';
import PathField, { type PathFieldRule } from '../common/PathField.vue';
import { AppIcon, UiAlert, UiButton, UiSelect, UiTooltip } from '@/components/ui';
import flagGb from '../../assets/flags/gb.svg';
import flagJp from '../../assets/flags/jp.svg';
import flagVn from '../../assets/flags/vn.svg';

const flagMap: Record<string, string> = {
  gb: flagGb,
  vn: flagVn,
  jp: flagJp,
};

const props = defineProps<{
  modelValueStable: string;
  modelValueLazer: string;
  osuStablePlaceholder: string;
  osuLazerPlaceholder: string;
  stableError?: string;
  lazerError?: string;
  showAutoDetectWarningInline: boolean;
  isGeneralDefault: boolean;
  isResetting: boolean;
  currentLocale: string;
  availableLocales: Array<{ value: string; text: string; flagCode: string }>;
}>();

const stableRules = computed<PathFieldRule[] | undefined>(() =>
  props.stableError ? [() => props.stableError || true] : undefined,
);

const lazerRules = computed<PathFieldRule[] | undefined>(() =>
  props.lazerError ? [() => props.lazerError || true] : undefined,
);

const emit = defineEmits<{
  (e: 'update:modelValueStable', val: string): void;
  (e: 'update:modelValueLazer', val: string): void;
  (e: 'update:currentLocale', val: string): void;
  (e: 'select-stable-path'): void;
  (e: 'select-lazer-path'): void;
  (e: 'reset-general'): void;
}>();

const osuStablePath = computed({
  get: () => props.modelValueStable,
  set: (val: string) => emit('update:modelValueStable', val),
});

const osuLazerPath = computed({
  get: () => props.modelValueLazer,
  set: (val: string) => emit('update:modelValueLazer', val),
});

const currentLocale = computed({
  get: () => props.currentLocale,
  set: (val: string | number) => emit('update:currentLocale', String(val)),
});

const localeOptions = computed(() =>
  props.availableLocales.map((loc) => ({
    value: loc.value,
    label: loc.text,
    flagCode: loc.flagCode,
  })),
);

const selectOsuStablePath = (): void => emit('select-stable-path');
const selectOsuLazerPath = (): void => emit('select-lazer-path');
const resetGeneralSettings = (): void => emit('reset-general');
</script>

<style scoped>
.flag-icon {
  display: inline-block;
  border-radius: 2px;
  object-fit: cover;
  box-shadow: 0 0 1px rgba(0, 0, 0, 0.35);
}
</style>
