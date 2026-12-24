<template>
  <TooltipProvider :delay-duration="350">
    <div
      :lang="currentLocale"
      class="app-root-shell flex h-screen max-h-screen w-full flex-col overflow-hidden bg-canvas text-ink"
    >
      <AppTitlebar
        :has-update-available="hasUpdateAvailable"
        :update-status="updateStatus"
        :error-context="errorContext"
        :distribution-type="distributionType"
        :latest-version="latestVersion"
        :update-progress="updateProgress"
        @check-updates="() => checkForUpdates(true)"
        @do-update="doUpdate"
        @install-update="installUpdate"
      />

      <div class="flex min-h-0 flex-1 overflow-hidden">
        <AppSidebar
          :theme-icon="themeIcon"
          :theme-label="themeLabel"
          :is-theme-transitioning="isThemeTransitioning"
          @toggle-theme="toggleTheme"
        />

        <main class="min-w-0 flex-1 overflow-hidden bg-canvas">
          <div
            ref="scrollHostRef"
            class="app-scroll-host h-full w-full overflow-x-hidden overflow-y-auto"
            :class="{ 'is-scrolling': isScrolling }"
            @scroll.passive="handleHostScroll"
          >
            <div class="min-h-full w-full">
              <router-view />
            </div>
          </div>
        </main>
      </div>

      <UiToast
        v-model:open="toastVisible"
        :message="toastMessage"
        :variant="toastVariant"
        :timeout="toastTimeout"
        :action-label="toastAction?.label ?? t('notifications.actions.dismiss')"
        @action="handleToastAction"
      />
    </div>
  </TooltipProvider>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { TooltipProvider } from 'reka-ui';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { THEME_PREF_KEY } from '@/config/frontendConstants';
import AppSidebar from './components/layout/AppSidebar.vue';
import AppTitlebar from './components/layout/AppTitlebar.vue';
import UiToast from './components/ui/UiToast.vue';
import { useUpdater } from './composables/useUpdater';

type ToastVariant = 'info' | 'success' | 'warning' | 'danger';

const { t, locale } = useI18n();
const router = useRouter();
const scrollHostRef = ref<HTMLElement | null>(null);
const isScrolling = ref(false);
let scrollHideTimer: ReturnType<typeof setTimeout> | null = null;

const handleHostScroll = (): void => {
  if (!isScrolling.value) {
    isScrolling.value = true;
  }
  if (scrollHideTimer !== null) {
    clearTimeout(scrollHideTimer);
  }
  scrollHideTimer = setTimeout(() => {
    isScrolling.value = false;
    scrollHideTimer = null;
  }, 900);
};
const routeScrollPositions = new Map<string, number>();
let removeBeforeEachGuard: (() => void) | null = null;
let removeAfterEachHook: (() => void) | null = null;

const {
  hasUpdateAvailable,
  updateStatus,
  errorContext,
  latestVersion,
  updateProgress,
  distributionType,
  checkForUpdates,
  doUpdate,
  installUpdate,
  initialize: initializeUpdater,
  teardown: teardownUpdater,
} = useUpdater();

const currentTheme = ref<'light' | 'dark'>('dark');
const toastVisible = ref(false);
const toastMessage = ref('');
const toastVariant = ref<ToastVariant>('info');
const toastTimeout = ref(4000);
const toastAction = ref<{ label: string; onClick: () => void } | null>(null);
let unsubscribeDatabaseSync: (() => void) | null = null;

watch(
  () => locale.value,
  (newLocale) => {
    if (typeof document !== 'undefined') {
      document.documentElement.lang = newLocale;
    }
  },
  { immediate: true },
);

const showToast = (
  message: string,
  color = 'info',
  timeout = 4000,
  action?: { label: string; onClick: () => void },
): void => {
  toastMessage.value = message;
  toastVariant.value = color === 'error' ? 'danger' : (color as ToastVariant);
  toastTimeout.value = timeout;
  toastAction.value = action ?? null;
  toastVisible.value = true;
};

const handleToastAction = (): void => {
  toastAction.value?.onClick();
};

const setupGlobalDatabaseSyncListener = (): void => {
  if (unsubscribeDatabaseSync || !window.electronAPI?.database?.onSyncProgress) return;
  unsubscribeDatabaseSync = window.electronAPI.database.onSyncProgress((progress) => {
    if (progress.phase === 'error') {
      showToast(
        t('notifications.syncError.message', {
          error: progress.error || t('settings.database.error'),
        }),
        'error',
        6000,
        {
          label: t('notifications.syncError.viewSettings'),
          onClick: () => {
            toastVisible.value = false;
            void router.push('/settings');
          },
        },
      );
    }
  });
};

const currentLocale = computed(() => locale.value);
const themeIcon = computed(() =>
  currentTheme.value === 'light' ? '$weatherNight' : '$weatherSunny',
);
const themeLabel = computed(() =>
  currentTheme.value === 'light' ? t('theme.dark') : t('theme.light'),
);

const applyThemeClasses = (isDark: boolean): void => {
  const nextTheme: 'light' | 'dark' = isDark ? 'dark' : 'light';
  currentTheme.value = nextTheme;
  document.documentElement.classList.toggle('theme-dark', isDark);
  document.documentElement.classList.toggle('theme-light', !isDark);
};

const syncThemeFromLocalPreference = (): void => {
  const isDark = localStorage.getItem(THEME_PREF_KEY) !== 'light';
  applyThemeClasses(isDark);
};

const runIdleTask = (task: () => void): void => {
  if (typeof window !== 'undefined' && 'requestIdleCallback' in window) {
    window.requestIdleCallback(task, { timeout: 3000 });
  } else {
    setTimeout(task, 1500);
  }
};

const prefetchSecondaryViews = (): void => {
  runIdleTask(() => {
    void import('./components/Settings.vue');
    void import('./components/Download.vue');
  });
};

const getScrollElement = (): HTMLElement | null => scrollHostRef.value;

const saveRouteScrollPosition = (path: string): void => {
  const scrollElement = getScrollElement();
  if (!scrollElement) return;
  routeScrollPositions.set(path, scrollElement.scrollTop);
};

const restoreRouteScrollPosition = (path: string): void => {
  const targetTop = routeScrollPositions.get(path) ?? 0;
  const scrollElement = getScrollElement();
  if (!scrollElement) return;
  scrollElement.scrollTop = targetTop;
};

const setupRouteScrollMemory = (): void => {
  removeBeforeEachGuard = router.beforeEach((_to, from, next) => {
    saveRouteScrollPosition(from.fullPath);
    next();
  });

  removeAfterEachHook = router.afterEach((to) => {
    setTimeout(() => {
      restoreRouteScrollPosition(to.fullPath);
    }, 0);
  });

  setTimeout(() => {
    restoreRouteScrollPosition(router.currentRoute.value.fullPath);
  }, 0);
};

const isThemeTransitioning = ref(false);

const saveDarkMode = (isDark: boolean): void => {
  const nextTheme = isDark ? 'dark' : 'light';
  localStorage.setItem(THEME_PREF_KEY, nextTheme);
  applyThemeClasses(isDark);
  void window.electronAPI?.settings?.update({ theme: nextTheme }).catch(() => {});
};

const toggleTheme = async (): Promise<void> => {
  if (isThemeTransitioning.value) return;
  const isDark = currentTheme.value !== 'dark';

  const applyTheme = (): void => {
    saveDarkMode(isDark);
  };

  const doc = typeof document !== 'undefined' ? document : null;
  const supportsViewTransition = Boolean(
    doc &&
      typeof doc.startViewTransition === 'function' &&
      !window.matchMedia('(prefers-reduced-motion: reduce)').matches,
  );

  isThemeTransitioning.value = true;
  document.documentElement.classList.add('disable-theme-transitions');

  if (!supportsViewTransition) {
    applyTheme();
    void document.documentElement.offsetHeight;
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        document.documentElement.classList.remove('disable-theme-transitions');
        isThemeTransitioning.value = false;
      });
    });
    return;
  }

  try {
    const transition = doc!.startViewTransition(async () => {
      applyTheme();
      await nextTick();
    });

    await transition.ready;

    const endRadius = Math.hypot(window.innerWidth, window.innerHeight);

    const animation = document.documentElement.animate(
      {
        clipPath: ['circle(0px at 0% 100%)', `circle(${endRadius}px at 0% 100%)`],
      },
      {
        duration: 380,
        easing: 'cubic-bezier(0.4, 0, 0.2, 1)',
        pseudoElement: '::view-transition-new(root)',
      },
    );

    await animation.finished;
  } catch (error) {
    console.debug('Theme view transition interrupted:', error);
  } finally {
    document.documentElement.classList.remove('disable-theme-transitions');
    isThemeTransitioning.value = false;
  }
};

onMounted(() => {
  syncThemeFromLocalPreference();
  setupRouteScrollMemory();
  setupGlobalDatabaseSyncListener();
  void initializeUpdater();

  runIdleTask(() => {
    prefetchSecondaryViews();
  });
});

onBeforeUnmount(() => {
  if (scrollHideTimer !== null) {
    clearTimeout(scrollHideTimer);
    scrollHideTimer = null;
  }
  document.documentElement.classList.remove('disable-theme-transitions');
  saveRouteScrollPosition(router.currentRoute.value.fullPath);
  removeBeforeEachGuard?.();
  removeAfterEachHook?.();
  removeBeforeEachGuard = null;
  removeAfterEachHook = null;
  unsubscribeDatabaseSync?.();
  unsubscribeDatabaseSync = null;
  teardownUpdater();
});
</script>
