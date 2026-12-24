<script setup lang="ts">
import { computed } from 'vue';
import { SliderRange, SliderRoot, SliderThumb, SliderTrack } from 'reka-ui';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

interface Props {
  modelValue: number | [number, number];
  min?: number;
  max?: number;
  step?: number;
  minStepsBetweenThumbs?: number;
  disabled?: boolean;
  thumbLabels?: [string] | [string, string];
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  min: 0,
  max: 100,
  step: 1,
  minStepsBetweenThumbs: 0,
  disabled: false,
  thumbLabels: undefined,
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: number | [number, number]];
  valueCommit: [value: number | [number, number]];
}>();

const isRange = computed(() => Array.isArray(props.modelValue));
const internalValue = computed<number[]>(() =>
  Array.isArray(props.modelValue) ? props.modelValue : [props.modelValue],
);
const isFullUntouchedRange = computed(
  () =>
    isRange.value &&
    internalValue.value.length >= 2 &&
    internalValue.value[0] <= props.min &&
    internalValue.value[1] >= props.max,
);

function toExternalValue(next: number[] | undefined): number | [number, number] | null {
  if (!next || next.length === 0) return null;
  if (isRange.value) {
    return [next[0] ?? props.min, next[1] ?? props.max];
  }
  return next[0] ?? props.min;
}

function handleUpdate(next: number[] | undefined) {
  const mapped = toExternalValue(next);
  if (mapped !== null) {
    emit('update:modelValue', mapped);
  }
}

function handleCommit(next: number[]) {
  const mapped = toExternalValue(next);
  if (mapped !== null) {
    emit('valueCommit', mapped);
  }
}
</script>

<template>
  <SliderRoot
    :model-value="internalValue"
    :min="min"
    :max="max"
    :step="step"
    :min-steps-between-thumbs="minStepsBetweenThumbs"
    :disabled="disabled"
    :class="cn(
      'relative flex h-5 w-full touch-none items-center select-none',
      disabled && 'pointer-events-none opacity-50',
      props.class,
    )"
    @update:model-value="handleUpdate"
    @value-commit="handleCommit"
  >
    <SliderTrack class="relative h-1.5 w-full grow overflow-hidden rounded-full bg-panel-hover">
      <SliderRange
        :class="cn(
          'absolute h-full rounded-full transition-colors duration-150',
          isFullUntouchedRange ? 'bg-ink-muted/30' : 'bg-accent-pink',
        )"
      />
    </SliderTrack>
    <SliderThumb
      v-for="(_, index) in internalValue"
      :key="index"
      :aria-label="thumbLabels?.[index]"
      :class="cn(
        'block h-3.5 w-3.5 cursor-grab rounded-full border-2 bg-panel shadow-xs transition-[transform,border-color] duration-100 hover:scale-110 hover:border-accent-pink active:cursor-grabbing focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink',
        isFullUntouchedRange ? 'border-border-strong' : 'border-accent-pink',
      )"
    />
  </SliderRoot>
</template>
