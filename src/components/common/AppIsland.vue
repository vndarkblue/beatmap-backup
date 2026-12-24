<template>
  <section :class="cn('view-card overflow-hidden', cardClass)">
    <header
      v-if="$slots.title || title || icon"
      class="flex items-center justify-between gap-3 border-b border-border-subtle px-5 py-4 select-none"
    >
      <div class="flex min-w-0 flex-1 items-center gap-2.5">
        <AppIcon
          v-if="icon"
          :icon="icon"
          :size="20"
          class="shrink-0 text-ink-muted"
        />
        <div class="min-w-0 flex-1">
          <h2 class="truncate text-[1.0625rem] font-semibold tracking-[-0.01em] text-ink">
            <slot name="title">{{ title }}</slot>
          </h2>
          <p v-if="subtitle" class="mt-0.5 text-[0.8125rem] font-normal text-ink-2">
            {{ subtitle }}
          </p>
        </div>
      </div>
      <div v-if="$slots['header-extra']" class="flex shrink-0 items-center gap-2">
        <slot name="header-extra" />
      </div>
    </header>

    <div :class="cn('app-island-content px-5 py-4.5', contentClass)">
      <slot />
    </div>

    <footer
      v-if="$slots.actions"
      class="flex flex-wrap items-center justify-end gap-2 border-t border-border-subtle bg-panel-muted/35 px-5 py-3"
    >
      <slot name="actions" />
    </footer>
  </section>
</template>

<script setup lang="ts">
import AppIcon from '@/components/ui/AppIcon.vue';
import { cn } from '@/utils/cn';

withDefaults(
  defineProps<{
    title?: string;
    subtitle?: string;
    icon?: string;
    cardClass?: string | string[] | Record<string, boolean>;
    contentClass?: string | string[] | Record<string, boolean>;
  }>(),
  {
    title: undefined,
    subtitle: undefined,
    icon: undefined,
    cardClass: undefined,
    contentClass: undefined,
  },
);
</script>

<style scoped>
.view-card.flex.flex-col > .app-island-content {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
}
</style>
