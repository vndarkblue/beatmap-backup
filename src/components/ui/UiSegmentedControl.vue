<script setup lang="ts">
import { computed } from 'vue';
import { TabsList, TabsRoot, TabsTrigger } from 'reka-ui';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

export interface UiSegmentOption {
  value: string | number;
  label: string;
  icon?: string;
  badge?: string | number;
  disabled?: boolean;
}

interface Props {
  modelValue: string | number;
  options: ReadonlyArray<UiSegmentOption>;
  size?: 'sm' | 'md';
  fullWidth?: boolean;
  ariaLabel?: string;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  size: 'md',
  fullWidth: false,
  ariaLabel: undefined,
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: string | number];
}>();

const selectedKey = computed(() => String(props.modelValue));

function handleValueChange(nextKey: unknown) {
  if (nextKey === null || nextKey === undefined) return;
  const keyStr = String(nextKey);
  const match = props.options.find((opt) => String(opt.value) === keyStr);
  if (match) {
    emit('update:modelValue', match.value);
  }
}
</script>

<template>
  <TabsRoot
    :model-value="selectedKey"
    activation-mode="automatic"
    :class="cn('inline-flex min-w-0', fullWidth && 'flex w-full', props.class)"
    @update:model-value="handleValueChange"
  >
    <TabsList
      :aria-label="ariaLabel"
      :class="cn(
        'inline-flex min-w-0 items-center gap-0.5 rounded-[8px] border border-border bg-panel-muted p-0.5',
        fullWidth && 'flex w-full',
      )"
    >
      <TabsTrigger
        v-for="option in options"
        :key="String(option.value)"
        :value="String(option.value)"
        :disabled="Boolean(option.disabled)"
        :class="cn(
          'inline-flex min-w-0 cursor-pointer items-center justify-center gap-1.5 rounded-[6px] border border-transparent font-semibold transition-all duration-150 select-none',
          'text-ink-muted hover:text-ink',
          'data-[state=active]:bg-panel-elevated data-[state=active]:text-ink data-[state=active]:border-border data-[state=active]:shadow-xs data-[state=active]:[&_svg]:text-accent-pink',
          'focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent-pink',
          'disabled:pointer-events-none disabled:opacity-45',
          fullWidth && 'flex-1',
          size === 'sm' ? 'h-8 px-3 text-[0.8125rem]' : 'h-9 px-3.5 text-sm',
        )"
      >
        <AppIcon v-if="option.icon" :icon="option.icon" :size="size === 'sm' ? 15 : 17" class="shrink-0" />
        <span class="truncate">{{ option.label }}</span>
        <span
          v-if="option.badge !== undefined && option.badge !== ''"
          class="shrink-0 rounded-full bg-accent-pink-soft px-1.5 py-0.5 text-[0.6875rem] font-bold tabular-nums text-accent-pink"
        >
          {{ option.badge }}
        </span>
      </TabsTrigger>
    </TabsList>
  </TabsRoot>
</template>
