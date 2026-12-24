<template>
  <svg
    :width="sizePx"
    :height="sizePx"
    viewBox="0 0 24 24"
    fill="none"
    role="progressbar"
    :aria-label="label || 'Loading'"
    :aria-valuenow="indeterminate ? undefined : clampedValue"
    aria-valuemin="0"
    aria-valuemax="100"
    :class="cn('inline-block shrink-0', indeterminate && 'ui-spinner-spin', props.class)"
  >
    <circle
      cx="12"
      cy="12"
      :r="radius"
      stroke="currentColor"
      :stroke-width="strokeWidth"
      class="opacity-20"
    />
    <circle
      cx="12"
      cy="12"
      :r="radius"
      stroke="currentColor"
      :stroke-width="strokeWidth"
      stroke-linecap="round"
      :stroke-dasharray="circumference"
      :stroke-dashoffset="dashOffset"
      class="origin-center -rotate-90 transition-[stroke-dashoffset] duration-150 ease-out"
    />
  </svg>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { cn } from '@/utils/cn'

const props = withDefaults(
  defineProps<{
    size?: number | string
    strokeWidth?: number
    indeterminate?: boolean
    value?: number
    label?: string
    class?: string
  }>(),
  {
    size: 16,
    strokeWidth: 2.5,
    indeterminate: true,
    value: 0
  }
)

const sizePx = computed(() => (typeof props.size === 'number' ? `${props.size}px` : props.size))
const radius = computed(() => Math.max(4, 12 - props.strokeWidth))
const circumference = computed(() => 2 * Math.PI * radius.value)
const clampedValue = computed(() => Math.min(100, Math.max(0, props.value ?? 0)))

const dashOffset = computed(() => {
  if (props.indeterminate) {
    return circumference.value * 0.68
  }
  return circumference.value * (1 - clampedValue.value / 100)
})
</script>

<style scoped>
@keyframes ui-spin {
  to {
    transform: rotate(360deg);
  }
}

.ui-spinner-spin {
  animation: ui-spin 0.85s linear infinite;
}

@media (prefers-reduced-motion: reduce) {
  .ui-spinner-spin {
    animation-duration: 2.5s;
  }
}
</style>
