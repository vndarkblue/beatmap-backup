<template>
  <div class="flex flex-col gap-4">
    <!-- 1. Download Behavior -->
    <AppIsland
      card-class="mb-0"
      icon="$tuneVariant"
      :title="$t('settings.downloadOptions.behaviorTitle')"
    >
      <template #header-extra>
        <UiTooltip :text="$t('settings.reset.download')" side="left">
          <UiButton
            variant="ghost"
            size="xs"
            icon-only
            icon="$restore"
            :lang="currentLocale"
            :disabled="isDownloadDefault || isResetting"
            :aria-label="$t('settings.reset.download')"
            @click="$emit('reset-download')"
          />
        </UiTooltip>
      </template>

      <!-- Thread Count -->
      <section class="flex flex-col gap-3 sm:flex-row sm:items-center">
        <div class="flex shrink-0 items-center gap-2 sm:min-w-[15rem]" :lang="currentLocale">
          <span class="text-sm font-semibold text-ink">{{ threadCountLabel }}</span>
          <UiTooltip :text="$t('settings.downloadOptions.threadCountHelp')" side="top">
            <button
              type="button"
              :aria-label="$t('settings.downloadOptions.threadCountHelp')"
              class="inline-flex h-5 w-5 cursor-help items-center justify-center rounded-full text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
            >
              <AppIcon icon="$helpCircleOutline" :size="17" />
            </button>
          </UiTooltip>
        </div>

        <div class="min-w-0 flex-1 px-1">
          <UiSlider
            v-model="threadCountModel"
            :min="1"
            :max="10"
            :step="1"
            :thumb-labels="[threadCountLabel]"
          />
        </div>
      </section>

      <div class="my-5 h-px bg-border-subtle" />

      <!-- Two column layout: Ignore existing vs Other options -->
      <div class="grid grid-cols-1 gap-5 sm:grid-cols-2 sm:gap-6">
        <section class="space-y-3">
          <h3 class="text-sm font-semibold text-ink" :lang="currentLocale">
            {{ $t('settings.downloadOptions.ignoreExisting') }}
          </h3>
          <div v-if="isStablePathValid || isLazerPathValid" class="grid grid-cols-2 gap-2.5">
            <UiClientToggle
              v-model="removeFromStable"
              client="stable"
              :label="$t('settings.database.stable')"
              :aria-label="$t('settings.downloadOptions.ignoreStable')"
              :disabled="!isStablePathValid"
              :subtitle="!isStablePathValid ? $t('settings.database.notConfigured') : undefined"
            />

            <UiClientToggle
              v-model="removeFromLazer"
              client="lazer"
              :label="$t('settings.database.lazer')"
              :aria-label="$t('settings.downloadOptions.ignoreLazer')"
              :disabled="!isLazerPathValid"
              :subtitle="!isLazerPathValid ? $t('settings.database.notConfigured') : undefined"
            />
          </div>
          <div
            v-else
            class="flex flex-col items-start gap-2.5 rounded-lg border border-dashed border-border bg-panel-muted/35 p-3.5"
          >
            <p class="text-[0.8125rem] leading-relaxed text-ink-2" :lang="currentLocale">
              {{ $t('settings.downloadOptions.ignoreExistingNoPaths') }}
            </p>
            <UiButton
              variant="outline"
              size="xs"
              prepend-icon="$cogOutline"
              @click="$emit('go-to-paths')"
            >
              {{ $t('settings.database.configurePathsCta') }}
            </UiButton>
          </div>
        </section>

        <section class="space-y-3 border-t border-border-subtle pt-4 sm:border-t-0 sm:border-l sm:pt-0 sm:pl-6">
          <h3 class="text-sm font-semibold text-ink" :lang="currentLocale">
            {{ $t('settings.downloadOptions.other') }}
          </h3>
          <div class="space-y-3">
            <UiSwitch
              v-model="noVideo"
              :label="$t('settings.downloadOptions.noVideo')"
            />
            <UiSwitch
              v-model="waitForDownloadsOnPause"
              :label="$t('settings.downloadOptions.waitForDownloads')"
              :description="waitForDownloadsHelpText"
            />
          </div>
        </section>
      </div>
    </AppIsland>

    <!-- 2. BeatConnect API Token -->
    <AppIsland
      card-class="mb-0"
      icon="$keyOutline"
    >
      <template #title>
        <span class="inline-flex max-w-full items-center gap-1.5">
          <span class="truncate">BeatConnect API</span>
          <UiTooltip :text="$t('settings.downloadOptions.beatconnectTokenHelp')" side="top">
            <button
              type="button"
              :aria-label="$t('settings.downloadOptions.beatconnectTokenHelp')"
              class="inline-flex h-5 w-5 shrink-0 cursor-help items-center justify-center rounded-full text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
            >
              <AppIcon icon="$helpCircleOutline" :size="16" />
            </button>
          </UiTooltip>
        </span>
      </template>

      <template #header-extra>
        <UiButton
          variant="outline"
          size="xs"
          append-icon="$openInNew"
          @click="openExternalUrl('https://beatconnect.io/api-info')"
        >
          {{ $t('settings.downloadOptions.beatconnectPatreonLink') }}
        </UiButton>
      </template>

      <form
        v-if="!hasBeatconnectToken || isEditingToken"
        class="flex flex-wrap items-center gap-2 sm:flex-nowrap"
        @submit.prevent="handleSaveToken"
      >
        <div class="min-w-0 flex-1">
          <UiInput
            v-model="tokenInput"
            :type="showToken ? 'text' : 'password'"
            autocomplete="off"
            autocorrect="off"
            :spellcheck="false"
            monospace
            :placeholder="$t('settings.downloadOptions.beatconnectTokenPlaceholder')"
          >
            <template #append>
              <button
                type="button"
                :aria-label="showToken ? 'Hide token' : 'Show token'"
                class="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
                @click="showToken = !showToken"
              >
                <AppIcon :icon="showToken ? '$eyeOff' : '$eye'" :size="16" />
              </button>
            </template>
          </UiInput>
        </div>

        <UiButton
          type="submit"
          variant="primary"
          size="md"
          :disabled="!tokenInput.trim()"
        >
          {{ $t('settings.downloadOptions.beatconnectTokenSave') }}
        </UiButton>

        <UiButton
          v-if="isEditingToken"
          variant="ghost"
          size="md"
          @click="cancelEditingToken"
        >
          {{ $t('settings.downloadOptions.beatconnectTokenCancel') }}
        </UiButton>
      </form>

      <div
        v-else
        class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-accent-green/30 bg-accent-green-soft/40 px-4 py-3"
      >
        <div class="flex min-w-0 flex-1 items-center gap-3">
          <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent-green-soft text-accent-green">
            <AppIcon icon="$checkCircle" :size="18" />
          </div>
          <div class="min-w-0 flex-1">
            <p class="truncate text-[13px] font-semibold text-ink">
              {{ $t('settings.downloadOptions.beatconnectTokenSaved') }}
            </p>
            <p class="truncate text-[12px] text-ink-2">
              {{ $t('settings.downloadOptions.beatconnectTokenActiveHint') }}
            </p>
          </div>
        </div>

        <div class="flex shrink-0 items-center gap-2">
          <UiButton variant="outline" size="xs" @click="startEditingToken">
            {{ $t('settings.downloadOptions.beatconnectTokenChange') }}
          </UiButton>
          <UiButton variant="danger-tonal" size="xs" @click="handleClearToken">
            {{ $t('settings.downloadOptions.beatconnectTokenClear') }}
          </UiButton>
        </div>
      </div>
    </AppIsland>

    <!-- 3. Beatmap Mirror Status -->
    <AppIsland
      card-class="mb-0"
      icon="$serverNetwork"
    >
      <template #title>
        <span class="inline-flex max-w-full items-center gap-1.5">
          <span class="truncate">{{ $t('settings.downloadOptions.mirrorsNetwork') }}</span>
          <UiTooltip :text="$t('settings.downloadOptions.mirrorsNetworkHelp')" side="top">
            <button
              type="button"
              :aria-label="$t('settings.downloadOptions.mirrorsNetworkHelp')"
              class="inline-flex h-5 w-5 shrink-0 cursor-help items-center justify-center rounded-full text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
            >
              <AppIcon icon="$helpCircleOutline" :size="16" />
            </button>
          </UiTooltip>
        </span>
      </template>

      <template #header-extra>
        <UiTooltip :text="$t('settings.downloadOptions.mirrorsRefresh')" side="left">
          <UiButton
            variant="ghost"
            size="xs"
            icon-only
            icon="$refresh"
            :loading="isLoadingMirrors"
            :aria-label="$t('settings.downloadOptions.mirrorsRefresh')"
            @click="$emit('refresh-mirrors')"
          />
        </UiTooltip>
      </template>

      <div
        v-if="isLoadingMirrors && (!mirrorStatuses || mirrorStatuses.length === 0)"
        class="flex justify-center py-6"
      >
        <UiSpinner :size="28" />
      </div>

      <div
        v-else-if="!mirrorStatuses || mirrorStatuses.length === 0"
        class="rounded-[0.5rem] border border-border-subtle bg-panel-muted/40 px-4 py-4 text-center text-[0.8125rem] text-ink-muted"
      >
        {{ $t('settings.downloadOptions.mirrorsEmpty') }}
      </div>

      <div v-else class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
        <div
          v-for="mirror in mirrorStatuses || []"
          :key="mirror.name"
          class="flex items-center justify-between gap-3 rounded-[0.5rem] border border-border bg-panel-muted/35 px-3.5 py-2.5"
        >
          <div class="flex min-w-0 flex-1 items-center gap-2.5">
            <span
              aria-hidden="true"
              :class="[
                'h-2.5 w-2.5 shrink-0 rounded-full',
                mirror.isOnline
                  ? 'bg-accent-green'
                  : mirror.isWarpBlocked
                    ? 'bg-warning'
                    : 'bg-danger',
              ]"
            />

            <div class="min-w-0 flex-1">
              <div class="flex min-w-0 items-center gap-1.5">
                <span class="truncate text-sm font-semibold text-ink">
                  {{ mirror.name }}
                </span>
                <UiTooltip
                  v-if="mirror.isWarpBlocked"
                  :text="$t('settings.downloadOptions.mirrorWarpBlocked')"
                  side="top"
                >
                  <button
                    type="button"
                    :aria-label="$t('settings.downloadOptions.mirrorWarpBlocked')"
                    class="inline-flex shrink-0 cursor-help items-center text-warning"
                  >
                    <AppIcon icon="$alert" :size="15" />
                  </button>
                </UiTooltip>
                <UiTooltip
                  v-else-if="!mirror.isOnline && mirror.error"
                  :text="mirror.error"
                  side="top"
                >
                  <button
                    type="button"
                    :aria-label="mirror.error"
                    class="inline-flex shrink-0 cursor-help items-center text-danger"
                  >
                    <AppIcon icon="$alert" :size="15" />
                  </button>
                </UiTooltip>
              </div>
              <p
                v-if="mirror.name === 'BeatConnect'"
                class="truncate text-xs text-ink-muted"
              >
                {{ hasBeatconnectToken ? 'BeatConnect API (5x)' : 'Basic (2x)' }}
              </p>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-2">
            <span
              v-if="mirror.isOnline && mirror.responseTimeMs !== null"
              class="font-mono text-[0.8125rem] font-medium text-ink-muted tabular-nums"
            >
              {{ mirror.responseTimeMs }}ms
            </span>
            <UiBadge :variant="getMirrorBadgeVariant(mirror)" size="xs">
              {{ getMirrorCapText(mirror.name) }}
            </UiBadge>
          </div>
        </div>
      </div>
    </AppIsland>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIsland from '../common/AppIsland.vue';
import {
  AppIcon,
  UiBadge,
  UiButton,
  UiClientToggle,
  UiInput,
  UiSlider,
  UiSpinner,
  UiSwitch,
  UiTooltip,
} from '@/components/ui';
import type { UiBadgeVariant } from '@/components/ui/UiBadge.vue';
import type { MirrorStatus } from '@/preload/electronApiTypes';

const props = defineProps<{
  modelValueThreadCount: number;
  modelValueRemoveFromStable: boolean;
  modelValueRemoveFromLazer: boolean;
  modelValueNoVideo: boolean;
  modelValueWaitForDownloadsOnPause: boolean;
  threadCountLabel: string;
  isDownloadDefault: boolean;
  isResetting: boolean;
  isStablePathValid: boolean;
  isLazerPathValid: boolean;
  waitForDownloadsHelpText: string;
  currentLocale: string;
  hasBeatconnectToken?: boolean;
  mirrorStatuses?: MirrorStatus[];
  isLoadingMirrors?: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:modelValueThreadCount', val: number): void;
  (e: 'update:modelValueRemoveFromStable', val: boolean): void;
  (e: 'update:modelValueRemoveFromLazer', val: boolean): void;
  (e: 'update:modelValueNoVideo', val: boolean): void;
  (e: 'update:modelValueWaitForDownloadsOnPause', val: boolean): void;
  (e: 'reset-download'): void;
  (e: 'save-beatconnect-token', token: string): void;
  (e: 'clear-beatconnect-token'): void;
  (e: 'refresh-mirrors'): void;
  (e: 'go-to-paths'): void;
}>();

const threadCountModel = computed<number>({
  get: () => props.modelValueThreadCount,
  set: (val: number | [number, number]) => {
    emit('update:modelValueThreadCount', Array.isArray(val) ? val[0] : val);
  },
});

const removeFromStable = computed<boolean>({
  get: () => props.modelValueRemoveFromStable,
  set: (val: boolean | 'indeterminate') => emit('update:modelValueRemoveFromStable', val === true),
});

const removeFromLazer = computed<boolean>({
  get: () => props.modelValueRemoveFromLazer,
  set: (val: boolean | 'indeterminate') => emit('update:modelValueRemoveFromLazer', val === true),
});

const noVideo = computed({
  get: () => props.modelValueNoVideo,
  set: (val: boolean) => emit('update:modelValueNoVideo', val),
});

const waitForDownloadsOnPause = computed({
  get: () => props.modelValueWaitForDownloadsOnPause,
  set: (val: boolean) => emit('update:modelValueWaitForDownloadsOnPause', val),
});

const tokenInput = ref('');
const showToken = ref(false);
const isEditingToken = ref(false);

const handleSaveToken = (): void => {
  const trimmed = tokenInput.value.trim();
  if (trimmed) {
    emit('save-beatconnect-token', trimmed);
    tokenInput.value = '';
    isEditingToken.value = false;
  }
};

const handleClearToken = (): void => {
  emit('clear-beatconnect-token');
  tokenInput.value = '';
  isEditingToken.value = false;
};

const startEditingToken = (): void => {
  isEditingToken.value = true;
  tokenInput.value = '';
};

const cancelEditingToken = (): void => {
  isEditingToken.value = false;
  tokenInput.value = '';
};

const openExternalUrl = (url: string): void => {
  window.electronAPI?.system?.openExternal?.(url);
};

const getMirrorCapText = (name: string): string => {
  if (name === 'catboy.best') return 'Max 2';
  if (name === 'BeatConnect') {
    return props.hasBeatconnectToken ? 'Max 5 (Authed)' : 'Max 2 (Unauthed)';
  }
  return 'Max 3';
};

const getMirrorBadgeVariant = (mirror: MirrorStatus): UiBadgeVariant => {
  if (mirror.isWarpBlocked) return 'warning';
  if (mirror.isOnline && mirror.name === 'BeatConnect' && props.hasBeatconnectToken) return 'pink';
  return 'neutral';
};
</script>
