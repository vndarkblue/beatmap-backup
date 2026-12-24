<template>
  <AppIsland card-class="backup-scope-island">
    <UiAlert
      v-if="!isStablePathValid && !isLazerPathValid"
      variant="info"
      compact
      class="mb-4"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="min-w-0 flex-1">
          {{ $t('backup.sources.noPathsBanner') }}
        </span>
        <UiButton
          variant="outline"
          size="xs"
          prepend-icon="$cog"
          class="shrink-0"
          @click="$router.push('/settings')"
        >
          {{ $t('notifications.syncError.viewSettings') }}
        </UiButton>
      </div>
    </UiAlert>

    <!-- Section 1: Source Clients & Output Format -->
    <div class="mb-5 flex flex-col justify-between gap-5 md:flex-row">
      <!-- Source Selection -->
      <div class="min-w-0 flex-[1.08]">
        <div class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
          {{ $t('backup.sources.title') }}
        </div>
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <UiClientToggle
            v-model="stableBackup"
            client="stable"
            :disabled="!isStablePathValid"
            :subtitle="!isStablePathValid ? $t('settings.database.notConfigured') : undefined"
            :label="$t('settings.database.stable')"
          />
          <UiClientToggle
            v-model="lazerBackup"
            client="lazer"
            :disabled="!isLazerPathValid"
            :subtitle="!isLazerPathValid ? $t('settings.database.notConfigured') : undefined"
            :label="$t('settings.database.lazer')"
          />
        </div>
      </div>

      <div class="hidden w-px bg-border-subtle md:block" />

      <!-- Output Format / Backup Mode Selection -->
      <div class="flex-1">
        <div class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
          {{ $t('backup.unified.backupMode') }}
        </div>
        <UiRadioGroup
          :model-value="outputFormat"
          :options="outputFormatOptions"
          @update:model-value="(val) => (outputFormat = val as 'bundle' | 'manifest')"
        />
      </div>
    </div>

    <!-- Section 2: 4 Unified Objects Scope List -->
    <div class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
      {{ $t('backup.unified.objectsTitle') }}
    </div>

    <div class="divide-y divide-border-subtle border-t border-border-subtle">
      <!-- 1. Beatmaps Row -->
      <div
        class="py-4 transition-opacity duration-200"
        :class="{ 'opacity-60': !includeBeatmaps }"
      >
        <div class="flex items-start gap-3">
          <UiCheckbox
            :model-value="includeBeatmaps"
            @update:model-value="(val) => (includeBeatmaps = val === true)"
          />
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <AppIcon icon="$playlistMusic" :size="18" class="text-ink-2" />
                <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.beatmaps') }}</span>
              </div>
            </div>

            <div class="mt-0.5 text-[0.8125rem] text-ink-2" :lang="currentLocale">
              {{ $t('backup.subtitle') }}
            </div>

            <div v-if="includeBeatmaps" class="mt-3 border-t border-border-subtle/60 pt-3">
              <div class="flex flex-col flex-wrap items-start gap-4 sm:flex-row sm:items-center">
                <UiSwitch
                  v-model="backupOnlineIds"
                  size="sm"
                  :label="$t('backup.content.onlineIds')"
                />
                <UiSwitch
                  v-model="backupLocalBeatmaps"
                  size="sm"
                  :disabled="isLiteMode"
                  :label="isLiteMode ? `${$t('backup.content.localBeatmaps')} (${$t('backup.unified.fullModeOnly')})` : $t('backup.content.localBeatmaps')"
                />
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 2. Skins Row -->
      <div
        class="py-4 transition-opacity duration-200"
        :class="{ 'opacity-60': !includeSkins || isLiteMode }"
      >
        <div class="flex items-start gap-3">
          <UiCheckbox
            :model-value="includeSkins"
            :disabled="isLiteMode"
            @update:model-value="(val) => (includeSkins = val === true)"
          />
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <AppIcon icon="$brush" :size="18" class="text-ink-2" />
                <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.skins') }}</span>
              </div>
              <div class="flex flex-wrap items-center gap-2.5">
                <UiBadge v-if="isLiteMode" size="xs" variant="neutral">
                  {{ $t('backup.unified.fullModeOnly') }}
                </UiBadge>
                <template v-else>
                  <span class="text-[0.8125rem] font-medium tabular-nums text-ink-muted">
                    {{ $t('backup.unified.selectedCountBadge', { selected: effectiveSkinCount, total: totalSkinsCount }) }}
                  </span>
                  <UiButton
                    v-if="includeSkins"
                    variant="outline"
                    size="xs"
                    prepend-icon="$tuneVariant"
                    @click="$emit('openSkins')"
                  >
                    {{ $t('backup.unified.manage') }}
                  </UiButton>
                </template>
              </div>
            </div>

            <div class="mt-0.5 text-[0.8125rem] text-ink-2" :lang="currentLocale">
              {{ $t('backup.skins.subtitle') }}
            </div>

            <div v-if="includeSkins && !isLiteMode && canMergeDuplicates" class="mt-3 border-t border-border-subtle/60 pt-3">
              <UiSwitch
                v-model="mergeDuplicateSkins"
                size="sm"
                :label="$t('backup.skins.mergeDuplicates')"
              />
            </div>
          </div>
        </div>
      </div>

      <!-- 3. Scores & Replays Row -->
      <div
        class="py-4 transition-opacity duration-200"
        :class="{ 'opacity-60': !includeScores || isLiteMode }"
      >
        <div class="flex items-start gap-3">
          <UiCheckbox
            :model-value="includeScores"
            :disabled="isLiteMode"
            @update:model-value="(val) => (includeScores = val === true)"
          />
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <AppIcon icon="$play" :size="18" class="text-ink-2" />
                <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.scores') }}</span>
              </div>
              <UiBadge v-if="isLiteMode" size="xs" variant="neutral">
                {{ $t('backup.unified.fullModeOnly') }}
              </UiBadge>
              <span v-else class="text-[0.8125rem] font-medium tabular-nums text-ink-muted">
                {{ $t('backup.unified.selectedScoresSummary', { count: totalScoresCount, pinned: pinnedCustomCount }) }}
              </span>
            </div>

            <div class="mt-0.5 text-[0.8125rem] text-ink-2" :lang="currentLocale">
              {{ $t('backup.replays.toggleHelp') }}
            </div>

            <div v-if="includeScores && !isLiteMode" class="mt-3 border-t border-border-subtle/60 pt-3">
              <DependencyPinningBanner v-if="pinnedCustomCount > 0" :count="pinnedCustomCount" class="mb-2" />
              <UiSwitch
                v-model="includeOrphanedAndExportedReplays"
                size="sm"
                :label="$t('backup.replays.orphanedToggle')"
              />
            </div>
          </div>
        </div>
      </div>

      <!-- 4. Collections Row -->
      <div
        class="pt-4 transition-opacity duration-200"
        :class="{ 'opacity-60': !includeCollections }"
      >
        <div class="flex items-start gap-3">
          <UiCheckbox
            :model-value="includeCollections"
            @update:model-value="(val) => (includeCollections = val === true)"
          />
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <AppIcon icon="$starBoxMultiple" :size="18" class="text-ink-2" />
                <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.collections') }}</span>
              </div>
              <div class="flex flex-wrap items-center gap-2.5">
                <span class="text-[0.8125rem] font-medium tabular-nums text-ink-muted">
                  {{ $t('backup.unified.selectedCountBadge', { selected: effectiveCollectionCount, total: totalCollectionsCount }) }}
                </span>
                <UiButton
                  v-if="includeCollections"
                  variant="outline"
                  size="xs"
                  prepend-icon="$tuneVariant"
                  @click="$emit('openCollections')"
                >
                  {{ $t('backup.unified.manage') }}
                </UiButton>
              </div>
            </div>

            <div class="mt-0.5 text-[0.8125rem] text-ink-2" :lang="currentLocale">
              {{ $t('backup.collections.subtitle') }}
            </div>

            <div v-if="includeCollections && canMergeDuplicates" class="mt-3 border-t border-border-subtle/60 pt-3">
              <UiSwitch
                v-model="mergeCollectionNames"
                size="sm"
                :label="$t('backup.collection.mergeByName')"
              />
            </div>
          </div>
        </div>
      </div>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import AppIsland from '../common/AppIsland.vue'
import DependencyPinningBanner from './DependencyPinningBanner.vue'
import {
  AppIcon,
  UiAlert,
  UiBadge,
  UiButton,
  UiCheckbox,
  UiClientToggle,
  UiRadioGroup,
  UiSwitch,
  type UiRadioOption
} from '@/components/ui'

defineProps<{
  currentLocale: string
  isStablePathValid: boolean
  isLazerPathValid: boolean
  outputFormatOptions: UiRadioOption[]
  isLiteMode: boolean
  canMergeDuplicates: boolean
  effectiveSkinCount: number
  totalSkinsCount: number
  pinnedCustomCount: number
  totalScoresCount: number
  effectiveCollectionCount: number
  totalCollectionsCount: number
}>()

defineEmits<{
  openSkins: []
  openCollections: []
}>()

const stableBackup = defineModel<boolean>('stableBackup', { required: true })
const lazerBackup = defineModel<boolean>('lazerBackup', { required: true })
const outputFormat = defineModel<'bundle' | 'manifest'>('outputFormat', { required: true })
const includeBeatmaps = defineModel<boolean>('includeBeatmaps', { required: true })
const backupOnlineIds = defineModel<boolean>('backupOnlineIds', { required: true })
const backupLocalBeatmaps = defineModel<boolean>('backupLocalBeatmaps', { required: true })
const includeSkins = defineModel<boolean>('includeSkins', { required: true })
const mergeDuplicateSkins = defineModel<boolean>('mergeDuplicateSkins', { required: true })
const includeScores = defineModel<boolean>('includeScores', { required: true })
const includeOrphanedAndExportedReplays = defineModel<boolean>(
  'includeOrphanedAndExportedReplays',
  { required: true }
)
const includeCollections = defineModel<boolean>('includeCollections', { required: true })
const mergeCollectionNames = defineModel<boolean>('mergeCollectionNames', { required: true })
</script>

<style scoped>
:deep(.backup-scope-island) {
  width: 100% !important;
  max-width: 100% !important;
  margin: 0 !important;
}
</style>
