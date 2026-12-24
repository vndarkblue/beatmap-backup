<template>
  <AppIsland card-class="mb-0">
    <div class="space-y-5">
      <!-- App Header Banner -->
      <div class="flex flex-wrap items-center gap-4">
        <img
          :src="logoUrl"
          alt="osu!backup logo"
          class="h-16 w-16 shrink-0 rounded-full border border-border object-cover"
        />

        <div class="min-w-0 flex-1 space-y-1.5">
          <div class="flex flex-wrap items-center gap-2">
            <span class="text-2xl font-bold tracking-tight text-ink">osu!backup</span>
            <UiBadge v-if="displayAppVersion" variant="pink" size="xs">
              v{{ displayAppVersion }}
            </UiBadge>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <span class="text-[0.8125rem] text-ink-muted">
              {{ $t('settings.about.installationType') }}:
            </span>
            <UiBadge variant="neutral" size="xs">
              {{ distributionLabel }}
            </UiBadge>
          </div>
        </div>
      </div>

      <div class="h-px bg-border-subtle" />

      <!-- Description -->
      <p class="text-sm leading-relaxed text-ink-2" :lang="currentLocale">
        {{ $t('settings.about.description') }}
      </p>

      <!-- Inline Update Info & Changelog Section -->
      <div
        v-if="
          updateStatus === 'available' ||
          updateStatus === 'downloading' ||
          updateStatus === 'downloaded'
        "
        class="space-y-3 rounded-xl border border-accent-pink/30 bg-accent-pink-soft/35 p-4"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <AppIcon icon="$update" :size="18" class="shrink-0 text-accent-pink" />
            <span class="text-[13.5px] font-bold text-ink">
              {{ $t('updater.newVersionAvailable') }}:
              <span class="text-accent-pink tabular-nums">v{{ latestVersion }}</span>
            </span>
            <span
              v-if="formattedReleaseDate(currentLocale)"
              class="text-[12px] text-ink-muted tabular-nums"
            >
              ({{ formattedReleaseDate(currentLocale) }})
            </span>
          </div>

          <UiBadge variant="pink" size="xs">
            {{ distributionLabel }}
          </UiBadge>
        </div>

        <UiAlert v-if="distributionType === 'win-portable'" variant="info" compact icon="$helpCircleOutline">
          {{ $t('updater.portableNotice') }}
        </UiAlert>
        <UiAlert
          v-else-if="distributionType === 'linux-appimage' || distributionType === 'linux-other'"
          variant="info"
          compact
          icon="$downloadBox"
        >
          {{ $t('updater.linuxNotice') }}
        </UiAlert>

        <!-- Changelog / Release Notes Box -->
        <div
          v-if="releaseNotes"
          class="max-h-[180px] overflow-y-auto rounded-lg border border-border bg-panel p-3"
        >
          <div class="mb-1.5 flex items-center gap-1.5 text-[11.5px] font-semibold text-ink-muted">
            <AppIcon icon="$fileDocumentOutline" :size="14" />
            <span>{{ $t('updater.changelog') }}</span>
          </div>
          <!-- eslint-disable vue/no-v-html -- sanitized via strict HTML whitelist and URL sanitization in sanitizedReleaseNotes -->
          <div
            class="release-notes-content text-[12.5px] select-text"
            @click="handleChangelogClick"
            v-html="sanitizedReleaseNotes"
          />
          <!-- eslint-enable vue/no-v-html -->
        </div>

        <!-- Download Progress -->
        <div v-if="updateStatus === 'downloading'" class="space-y-1.5">
          <div class="flex items-center justify-between text-[12px] font-medium">
            <span class="text-ink">{{ $t('updater.downloading') }}</span>
            <span class="font-bold text-accent-pink tabular-nums">
              {{ Math.round(updateProgress.percent) }}%
            </span>
          </div>
          <UiProgressBar :model-value="updateProgress.percent" size="sm" />
          <div class="flex items-center justify-between text-[11.5px] text-ink-muted tabular-nums">
            <span>{{ formattedTransferred }}</span>
            <span>{{ formattedSpeed }}</span>
          </div>
        </div>

        <!-- Update Action Button -->
        <div class="flex items-center justify-end gap-2">
          <UiButton
            v-if="updateStatus === 'downloaded' && isInstaller"
            variant="primary"
            size="sm"
            prepend-icon="$refresh"
            @click="installUpdate"
          >
            {{ $t('updater.restartAndInstall') }}
          </UiButton>

          <UiButton
            v-else-if="updateStatus === 'available'"
            variant="primary"
            size="sm"
            :prepend-icon="isPortableOrOther ? '$export' : '$download'"
            @click="doUpdate"
          >
            {{ updateActionLabel }}
          </UiButton>
        </div>
      </div>

      <!-- Actions & External Links -->
      <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div class="flex flex-wrap items-center gap-2.5">
          <UiButton
            variant="outline"
            size="sm"
            prepend-icon="$update"
            :loading="updateStatus === 'checking'"
            :lang="currentLocale"
            @click="() => checkForUpdates(true)"
          >
            {{ $t('updater.checkUpdate') }}
          </UiButton>

          <span
            v-if="updateStatus === 'up-to-date'"
            class="inline-flex items-center gap-1 text-[12.5px] font-medium text-accent-green"
          >
            <AppIcon icon="$checkCircle" :size="16" />
            {{ $t('updater.upToDate') }}
          </span>

          <span
            v-else-if="updateStatus === 'error'"
            class="inline-flex items-center gap-1 text-[12.5px] font-medium text-danger"
          >
            <AppIcon icon="$alertCircle" :size="16" />
            {{ errorMessage || $t('updater.defaultError') }}
          </span>

          <UiButton
            variant="ghost"
            size="sm"
            append-icon="$openInNew"
            :lang="currentLocale"
            @click="openGitHub"
          >
            GitHub Repository
          </UiButton>
        </div>

        <span class="text-[12px] text-ink-muted tabular-nums">
          MIT License · © 2026 vnDarkBlue
        </span>
      </div>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import AppIsland from '../common/AppIsland.vue';
import {
  AppIcon,
  UiAlert,
  UiBadge,
  UiButton,
  UiProgressBar,
} from '@/components/ui';
import logoUrl from '../../assets/logo.png';
import { useUpdater } from '../../composables/useUpdater';

defineProps<{
  currentLocale: string;
}>();

const { t } = useI18n();
const appVersion = ref('');

const {
  updateStatus,
  latestVersion,
  distributionType,
  updateProgress,
  releaseNotes,
  errorMessage,
  isInstaller,
  isPortableOrOther,
  formattedReleaseDate,
  formattedTransferred,
  formattedSpeed,
  distributionLabel,
  initialize: initializeUpdater,
  checkForUpdates,
  doUpdate,
  installUpdate,
} = useUpdater();

const displayAppVersion = computed(() => {
  const v = appVersion.value || (typeof __APP_VERSION__ !== 'undefined' ? __APP_VERSION__ : '');
  return v.replace(/^v/, '');
});

const updateActionLabel = computed(() => {
  if (isPortableOrOther.value) return t('updater.goToRelease');
  if (distributionType.value === 'linux-appimage') return t('updater.downloadAppImage');
  return t('updater.downloadAndInstall');
});

const openGitHub = (): void => {
  if (window.electronAPI?.system?.openExternal) {
    void window.electronAPI.system.openExternal('https://github.com/vndarkblue/beatmap-backup');
  } else {
    window.open('https://github.com/vndarkblue/beatmap-backup', '_blank');
  }
};

const handleChangelogClick = (event: MouseEvent): void => {
  const target = (event.target as HTMLElement)?.closest('a');
  if (target && target.href) {
    event.preventDefault();
    if (window.electronAPI?.system?.openExternal) {
      void window.electronAPI.system.openExternal(target.href);
    } else {
      window.open(target.href, '_blank');
    }
  }
};

const sanitizedReleaseNotes = computed(() => {
  if (!releaseNotes.value) return '';

  let content = releaseNotes.value.trim();
  const hasHtmlTags = /<[a-z][\s\S]*>/i.test(content);

  if (!hasHtmlTags) {
    content = content.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    content = content.replace(/^###?\s+(.+)$/gm, '<h4 class="font-bold my-1">$1</h4>');
    content = content.replace(/^#\s+(.+)$/gm, '<h3 class="font-bold my-1">$1</h3>');
    content = content.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>');
    content = content.replace(/`([^`]+)`/g, '<code>$1</code>');
    content = content.replace(
      /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
      '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>',
    );
    content = content.replace(
      /(?<!href="|">)(https?:\/\/[^\s<]+)/g,
      '<a href="$1" target="_blank" rel="noopener noreferrer">$1</a>',
    );

    const lines = content.split(/\r?\n/);
    const formattedLines: string[] = [];
    let inList = false;

    for (const line of lines) {
      const listMatch = line.match(/^(\s*)[*-]\s+(.+)$/);
      if (listMatch) {
        if (!inList) {
          formattedLines.push('<ul>');
          inList = true;
        }
        formattedLines.push(`<li>${listMatch[2]}</li>`);
      } else {
        if (inList) {
          formattedLines.push('</ul>');
          inList = false;
        }
        if (line.trim()) {
          formattedLines.push(`<p>${line}</p>`);
        }
      }
    }
    if (inList) {
      formattedLines.push('</ul>');
    }
    content = formattedLines.join('\n');
  }

  content = content.replace(
    /<\/?(script|style|iframe|object|embed|form|input|button|link|meta)[\s\S]*?>/gi,
    '',
  );
  content = content.replace(/\s+on[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, '');
  content = content.replace(/(href|src)\s*=\s*["']\s*javascript:[^"']*["']/gi, '$1="#"');

  return content;
});

onMounted(async () => {
  try {
    if (window.electronAPI?.updater?.getAppVersion) {
      appVersion.value = await window.electronAPI.updater.getAppVersion();
    }
  } catch (err) {
    console.warn('Failed to load app version:', err);
  }
  void initializeUpdater();
});
</script>

<style scoped>
.release-notes-content {
  line-height: 1.6;
  word-break: break-word;
  color: var(--text-foreground);
}

.release-notes-content :deep(p) {
  margin-bottom: 6px;
}

.release-notes-content :deep(p:last-child) {
  margin-bottom: 0;
}

.release-notes-content :deep(ul),
.release-notes-content :deep(ol) {
  padding-left: 20px;
  margin-bottom: 6px;
}

.release-notes-content :deep(li) {
  margin-bottom: 3px;
}

.release-notes-content :deep(a) {
  color: var(--accent-pink);
  text-decoration: underline;
  text-underline-offset: 2px;
  cursor: pointer;
  transition: opacity 0.15s;
}

.release-notes-content :deep(a:hover) {
  opacity: 0.8;
}

.release-notes-content :deep(code),
.release-notes-content :deep(tt) {
  font-family: var(--font-mono);
  font-size: 0.85em;
  background: var(--accent-pink-soft);
  color: var(--accent-pink);
  padding: 1px 5px;
  border-radius: 4px;
}

.release-notes-content :deep(strong),
.release-notes-content :deep(b) {
  font-weight: 700;
}

.release-notes-content :deep(h1),
.release-notes-content :deep(h2),
.release-notes-content :deep(h3),
.release-notes-content :deep(h4) {
  font-size: 0.9rem;
  font-weight: 700;
  margin-top: 8px;
  margin-bottom: 4px;
  color: var(--text-foreground);
}
</style>
