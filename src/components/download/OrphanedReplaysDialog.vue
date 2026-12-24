<template>
  <UiDialog
    :open="modelValue"
    :title="$t('orphanedDialog.title')"
    :description="$t('orphanedDialog.subtitle')"
    icon="$restoreAlert"
    icon-variant="warning"
    size="xl"
    persistent
    @update:open="$emit('update:modelValue', $event)"
  >
    <div class="max-h-[420px] overflow-auto rounded-xl border border-border bg-panel-muted/25">
      <table class="w-full border-collapse text-left text-[12.5px]">
        <thead class="sticky top-0 z-10 border-b border-border bg-panel-elevated text-[11px] font-bold tracking-wider uppercase text-ink-2">
          <tr>
            <th class="px-3 py-2.5">{{ $t('orphanedDialog.table.file') }}</th>
            <th class="px-3 py-2.5">{{ $t('orphanedDialog.table.player') }}</th>
            <th class="px-3 py-2.5">{{ $t('orphanedDialog.table.map') }}</th>
            <th class="px-3 py-2.5 text-center">{{ $t('orphanedDialog.table.date') }}</th>
            <th class="px-3 py-2.5 text-center">{{ $t('orphanedDialog.table.mods') }}</th>
            <th class="px-3 py-2.5">{{ $t('orphanedDialog.table.reason') }}</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-border-subtle">
          <tr
            v-for="(replay, index) in orphanedReplays"
            :key="index"
            class="transition-colors hover:bg-panel-hover"
          >
            <td
              class="max-w-[160px] truncate px-3 py-2 font-mono text-[12px] text-ink select-text"
              :title="replay.replayFile || ''"
            >
              {{ replay.replayFile ? replay.replayFile.replace(/^replays\//, '') : '—' }}
            </td>
            <td class="px-3 py-2 font-medium text-ink">
              {{ replay.playerName || '—' }}
            </td>
            <td class="max-w-[220px] px-3 py-2">
              <div v-if="replay.beatmapTitle" class="truncate font-medium text-ink">
                {{ replay.beatmapTitle }}
              </div>
              <code
                class="font-mono text-[11px] text-ink-muted select-text"
                :title="replay.beatmapMd5"
              >
                {{
                  replay.beatmapMd5 && replay.beatmapMd5 !== 'Unknown MD5'
                    ? (replay.beatmapMd5.length > 16
                      ? `${replay.beatmapMd5.slice(0, 16)}...`
                      : replay.beatmapMd5)
                    : '—'
                }}
              </code>
            </td>
            <td class="px-3 py-2 text-center text-ink-muted tabular-nums">
              {{ replay.date || '—' }}
            </td>
            <td class="px-3 py-2 text-center">
              <UiBadge
                :variant="replay.modsStr && replay.modsStr !== 'None' ? 'pink' : 'neutral'"
                size="xs"
              >
                {{ replay.modsStr || 'None' }}
              </UiBadge>
            </td>
            <td class="px-3 py-2 text-danger">
              {{ replay.reason }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <template #footer>
      <UiButton
        v-if="quarantinedPath || backupPath"
        variant="secondary"
        size="sm"
        prepend-icon="$folderOpen"
        @click="openQuarantinedFolder"
      >
        {{ $t('orphanedDialog.openFolder') }}
      </UiButton>
      <UiButton
        variant="primary"
        size="sm"
        @click="$emit('update:modelValue', false)"
      >
        {{ $t('orphanedDialog.close') }}
      </UiButton>
    </template>
  </UiDialog>
</template>

<script setup lang="ts">
import { UiBadge, UiButton, UiDialog } from '@/components/ui';
import type { OrphanedReplayDetail } from '@/preload/electronApiTypes';

const props = defineProps<{
  modelValue: boolean;
  orphanedReplays: OrphanedReplayDetail[];
  quarantinedPath?: string;
  backupPath?: string;
}>();

defineEmits<{
  (e: 'update:modelValue', val: boolean): void;
}>();

async function openQuarantinedFolder(): Promise<void> {
  if (props.quarantinedPath) {
    try {
      const err = await window.electronAPI.system.openPath(props.quarantinedPath);
      if (err) {
        console.warn('Could not open quarantined folder, opening fallback:', err);
        if (props.backupPath) {
          await window.electronAPI.system.openPath(props.backupPath);
        }
      }
    } catch (e) {
      console.warn('Could not open folder:', e);
      if (props.backupPath) {
        try {
          await window.electronAPI.system.openPath(props.backupPath);
        } catch (fallbackErr) {
          console.warn('Could not open backup fallback:', fallbackErr);
        }
      }
    }
  } else if (props.backupPath) {
    try {
      await window.electronAPI.system.openPath(props.backupPath);
    } catch (e) {
      console.warn('Could not open backup folder:', e);
    }
  }
}
</script>
