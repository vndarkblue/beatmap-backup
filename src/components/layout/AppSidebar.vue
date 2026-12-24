<template>
  <aside
    class="app-sidebar flex h-full w-[6.75rem] shrink-0 flex-col justify-between border-r border-border-subtle bg-shell pt-3 pb-3.5 select-none"
  >
    <nav aria-label="Primary navigation" class="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto px-1.5">
      <UiTooltip
        v-for="item in navItems"
        :key="item.to"
        :text="$t(item.title)"
        side="right"
        :side-offset="8"
      >
        <button
          type="button"
          :aria-current="isItemActive(item.to) ? 'page' : undefined"
          :lang="currentLocale"
          :class="[
            'group relative flex w-full cursor-pointer flex-col items-center justify-center gap-1 rounded-[0.4375rem] px-1 py-2.5 text-center transition-colors duration-150',
            'focus-visible:outline-2 focus-visible:outline-accent-pink',
            isItemActive(item.to)
              ? 'bg-panel-hover font-semibold text-ink before:absolute before:left-0 before:top-2 before:bottom-2 before:w-[3px] before:rounded-r-full before:bg-accent-pink [&_svg]:text-accent-pink'
              : 'font-medium text-ink-muted hover:bg-panel-hover hover:text-ink',
          ]"
          @click="handleNavigate(item.to)"
        >
          <AppIcon :icon="item.icon" :size="22" class="shrink-0" />
          <span class="w-full truncate text-xs leading-tight">
            {{ $t(item.title) }}
          </span>
        </button>
      </UiTooltip>
    </nav>

    <div class="flex shrink-0 flex-col gap-1.5 px-1.5 pt-2 pb-1">
      <UiTooltip
        v-for="item in bottomItems"
        :key="item.to"
        :text="$t(item.title)"
        side="right"
        :side-offset="8"
      >
        <button
          type="button"
          :aria-current="isItemActive(item.to) ? 'page' : undefined"
          :lang="currentLocale"
          :class="[
            'group relative flex w-full cursor-pointer flex-col items-center justify-center gap-1 rounded-[0.4375rem] px-1 py-2 text-center transition-colors duration-150',
            'focus-visible:outline-2 focus-visible:outline-accent-pink',
            isItemActive(item.to)
              ? 'bg-panel-hover font-semibold text-ink before:absolute before:left-0 before:top-2 before:bottom-2 before:w-[3px] before:rounded-r-full before:bg-accent-pink [&_svg]:text-accent-pink'
              : 'font-medium text-ink-muted hover:bg-panel-hover hover:text-ink',
          ]"
          @click="handleNavigate(item.to)"
        >
          <AppIcon :icon="item.icon" :size="21" class="shrink-0" />
          <span class="w-full truncate text-xs leading-tight">
            {{ $t(item.title) }}
          </span>
        </button>
      </UiTooltip>

      <div class="mx-1.5 my-1 h-px bg-border-subtle" />

      <UiTooltip :text="themeLabel" side="right" :side-offset="8">
        <button
          type="button"
          :aria-label="themeLabel"
          :lang="currentLocale"
          class="flex w-full cursor-pointer flex-col items-center justify-center gap-1 rounded-[0.4375rem] px-1 py-2 text-center text-ink-muted transition-colors duration-150 hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink active:scale-[0.97]"
          @click="emit('toggle-theme')"
        >
          <AppIcon :icon="themeIcon" :size="21" class="theme-toggle-icon shrink-0" />
          <span class="w-full truncate text-xs font-medium leading-tight">
            {{ themeLabel }}
          </span>
        </button>
      </UiTooltip>
    </div>
  </aside>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { primaryRoutes, utilityRoutes } from '../../router';
import AppIcon from '@/components/ui/AppIcon.vue';
import UiTooltip from '@/components/ui/UiTooltip.vue';

withDefaults(
  defineProps<{
    themeIcon?: string;
    themeLabel?: string;
    isThemeTransitioning?: boolean;
  }>(),
  {
    themeIcon: '$weatherNight',
    themeLabel: '',
    isThemeTransitioning: false,
  },
);

const emit = defineEmits<{
  (e: 'toggle-theme'): void;
}>();

const router = useRouter();
const { locale } = useI18n();

const currentLocale = computed(() => locale.value);
const navItems = computed(() => primaryRoutes);
const bottomItems = computed(() => utilityRoutes);

const isItemActive = (to: string): boolean => {
  return router.currentRoute.value.path === to;
};

const handleNavigate = (path: string): void => {
  if (router.currentRoute.value.path !== path) {
    void router.push(path);
  }
};
</script>

<style scoped>
.theme-toggle-icon {
  view-transition-name: theme-toggle-icon;
  transition: transform 0.18s cubic-bezier(0.4, 0, 0.2, 1);
}

@media (prefers-reduced-motion: reduce) {
  .theme-toggle-icon {
    view-transition-name: none !important;
    transition: none !important;
  }
}
</style>
