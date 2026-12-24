<script setup lang="ts">
import { computed } from 'vue';
import { ProgressIndicator, ProgressRoot } from 'reka-ui';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

type ProgressTone = 'pink' | 'cyan' | 'success' | 'warning' | 'danger';
type ProgressSize = 'xs' | 'sm' | 'md';

interface Props {
  modelValue?: number | null;
  max?: number;
  indeterminate?: boolean;
  striped?: boolean;
  paused?: boolean;
  tone?: ProgressTone;
  size?: ProgressSize;
  label?: string;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  modelValue: 0,
  max: 100,
  indeterminate: false,
  striped: true,
  paused: false,
  tone: 'pink',
  size: 'md',
  label: undefined,
  class: '',
});

const clampedPct = computed(() => {
  if (props.indeterminate || props.modelValue === null || props.modelValue === undefined) return 0;
  const maxVal = props.max > 0 ? props.max : 100;
  return Math.max(0, Math.min(100, (props.modelValue / maxVal) * 100));
});

const sizeClassMap: Record<ProgressSize, string> = {
  xs: 'h-1',
  sm: 'h-1.5',
  md: 'h-2.5',
};

const toneClassMap: Record<ProgressTone, string> = {
  pink: 'bg-accent-pink',
  cyan: 'bg-accent-cyan',
  success: 'bg-accent-green',
  warning: 'bg-warning',
  danger: 'bg-danger',
};
</script>

<template>
  <ProgressRoot
    :model-value="indeterminate ? null : (modelValue ?? 0)"
    :max="max"
    :aria-label="label"
    :class="cn(
      'relative w-full overflow-hidden rounded-full bg-panel-hover',
      sizeClassMap[size],
      props.class,
    )"
  >
    <ProgressIndicator
      v-if="indeterminate"
      :class="cn('h-full w-2/5 rounded-full progress-indeterminate-bar', toneClassMap[tone])"
    />
    <ProgressIndicator
      v-else
      :class="cn(
        'h-full w-full rounded-full transition-transform duration-200 ease-out',
        striped && tone === 'pink' ? 'striped-progress-fill' : toneClassMap[tone],
        striped && tone === 'pink' && paused && 'is-paused',
      )"
      :style="{ transform: `translateX(-${100 - clampedPct}%)` }"
    />
  </ProgressRoot>
</template>
