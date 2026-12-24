<template>
  <AppIsland card-class="mb-0" content-class="px-6 py-14 text-center">
    <div class="mx-auto flex max-w-[34rem] flex-col items-center">
      <div class="mb-4 flex h-12 w-12 items-center justify-center rounded-[0.5rem] border border-border bg-panel-muted text-accent-pink">
        <AppIcon icon="$backupRestore" :size="24" />
      </div>

      <h2 class="mb-2 text-lg font-semibold text-ink" :lang="currentLocale">
        {{ $t('restore.selectBackupPrompt') }}
      </h2>
      <p class="mb-7 text-sm leading-relaxed text-ink-muted" :lang="currentLocale">
        {{ $t('restore.folder.helpText') }}
      </p>

      <div class="flex w-full max-w-[30rem] flex-col justify-center gap-3 sm:flex-row">
        <UiButton
          variant="primary"
          size="lg"
          prepend-icon="$fileDocument"
          class="flex-1"
          :loading="isInspecting"
          @click="$emit('selectFile')"
        >
          {{ $t('restore.selectFile') }}
        </UiButton>
        <UiButton
          variant="outline"
          size="lg"
          prepend-icon="$folderOpen"
          class="flex-1"
          :loading="isInspecting"
          @click="$emit('selectFolder')"
        >
          {{ $t('restore.selectFolder') }}
        </UiButton>
      </div>

      <div v-if="isInspecting" class="mt-6 w-full text-left">
        <BackupProgressCard
          :active="isInspecting"
          :stage-text="inspectStageText || $t('restore.inspecting')"
          :percent="inspectPercent"
          :indeterminate="inspectPercent === undefined || inspectPercent <= 0"
          :detail-text="inspectDetailText"
        />
      </div>

      <UiAlert
        v-if="inspectionError"
        variant="danger"
        closable
        class="mt-5 w-full text-left"
        @close="$emit('clearError')"
      >
        {{ inspectionError }}
      </UiAlert>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import AppIsland from '../common/AppIsland.vue'
import BackupProgressCard from '../backup/BackupProgressCard.vue'
import { AppIcon, UiAlert, UiButton } from '@/components/ui'

defineProps<{
  currentLocale: string
  isInspecting: boolean
  inspectStageText: string
  inspectPercent?: number
  inspectDetailText: string
  inspectionError: string
}>()

defineEmits<{
  selectFile: []
  selectFolder: []
  clearError: []
}>()
</script>
