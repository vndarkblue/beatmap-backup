<template>
  <div class="mb-4 space-y-3">
    <!-- Queue Header & Action Controls -->
    <div class="flex items-center justify-between gap-3">
      <div class="min-w-0">
        <h3 class="text-base font-bold text-ink">
          {{ $t('download.manager.queueOverview') }}
        </h3>
        <div
          :class="[
            'mt-0.5 inline-flex items-center gap-1.5 text-[0.8125rem] font-semibold',
            isPaused ? 'text-warning' : 'text-accent-pink',
          ]"
        >
          <span
            aria-hidden="true"
            :class="[
              'h-2 w-2 shrink-0 rounded-full',
              isPaused ? 'bg-warning' : 'queue-status-dot-running bg-accent-pink',
            ]"
          />
          <span>
            {{ isPaused ? $t('download.manager.paused') : $t('download.manager.running') }}
          </span>
        </div>
      </div>

      <div class="flex shrink-0 items-center gap-1.5">
        <UiButton
          v-if="!canDismiss"
          variant="tonal"
          size="sm"
          icon-only
          :icon="isPaused ? '$play' : '$pause'"
          :title="isPaused ? $t('download.manager.resume') : $t('download.manager.pause')"
          :aria-label="isPaused ? $t('download.manager.resume') : $t('download.manager.pause')"
          :lang="currentLocale"
          :disabled="confirmingStop"
          @click="$emit('toggle-pause')"
        />

        <template v-if="confirmingStop">
          <UiButton
            variant="danger"
            size="sm"
            icon-only
            icon="$check"
            :title="$t('download.manager.stopConfirmYes')"
            :aria-label="$t('download.manager.stopConfirmYes')"
            :lang="currentLocale"
            @click="$emit('confirm-stop')"
          />
          <UiButton
            variant="outline"
            size="sm"
            icon-only
            icon="$close"
            :title="$t('download.manager.stopConfirmNo')"
            :aria-label="$t('download.manager.stopConfirmNo')"
            :lang="currentLocale"
            @click="$emit('cancel-stop')"
          />
        </template>

        <UiButton
          v-else-if="!canDismiss"
          variant="danger-tonal"
          size="sm"
          icon-only
          icon="$stop"
          :title="$t('download.manager.stop')"
          :aria-label="$t('download.manager.stop')"
          :lang="currentLocale"
          @click="$emit('request-stop')"
        />

        <UiButton
          v-if="canDismiss"
          variant="outline"
          size="sm"
          icon-only
          icon="$close"
          :title="$t('download.manager.closeManager')"
          :aria-label="$t('download.manager.closeManager')"
          :lang="currentLocale"
          @click="$emit('dismiss-queue')"
        />
      </div>
    </div>

    <!-- Progress Bar with Striped Animation -->
    <div class="rounded-[0.5rem] border border-border bg-panel-muted/45 px-4 py-3.5">
      <div class="mb-2 flex items-center justify-between gap-2 text-[0.8125rem] font-semibold">
        <span class="text-ink-2">
          {{ $t('download.manager.progress') }}
        </span>
        <span class="text-ink tabular-nums">
          <span class="text-accent-pink">{{ completedFiles }}</span>
          / {{ totalFiles }} {{ $t('download.manager.files') }} ({{ Math.round(queueProgress) }}%)
        </span>
      </div>
      <UiProgressBar
        :model-value="queueProgress"
        :paused="isPaused"
        striped
        size="md"
      />
    </div>
  </div>
</template>

<script setup lang="ts">
import { UiButton, UiProgressBar } from '@/components/ui';

defineProps<{
  isPaused: boolean;
  confirmingStop: boolean;
  completedFiles: number;
  totalFiles: number;
  queueProgress: number;
  currentLocale: string;
  canDismiss?: boolean;
}>();

defineEmits<{
  (e: 'toggle-pause'): void;
  (e: 'request-stop'): void;
  (e: 'confirm-stop'): void;
  (e: 'cancel-stop'): void;
  (e: 'dismiss-queue'): void;
}>();
</script>

<style scoped>
.queue-status-dot-running {
  box-shadow: 0 0 6px var(--accent-pink);
  animation: statusDotPulse 2s infinite ease-in-out;
}

@keyframes statusDotPulse {
  0%,
  100% {
    opacity: 1;
    transform: scale(1);
  }
  50% {
    opacity: 0.4;
    transform: scale(0.85);
  }
}

@media (prefers-reduced-motion: reduce) {
  .queue-status-dot-running {
    animation: none;
  }
}
</style>
