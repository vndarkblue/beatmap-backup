<template>
  <svg
    v-if="pathData"
    :width="sizePx"
    :height="sizePx"
    viewBox="0 0 24 24"
    fill="currentColor"
    :role="label ? 'img' : undefined"
    :aria-label="label || undefined"
    :aria-hidden="label ? undefined : 'true'"
    :class="cn('inline-block shrink-0 align-middle', props.class)"
  >
    <path :d="pathData" />
  </svg>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import type { ClassValue } from 'clsx'
import { resolveIconPath } from '@/config/icons'
import { cn } from '@/utils/cn'

const props = withDefaults(
  defineProps<{
    icon?: string
    size?: number | string
    label?: string
    class?: ClassValue
  }>(),
  {
    size: 18
  }
)

const sizePx = computed(() => {
  if (typeof props.size === 'number') return `${props.size}px`
  if (/^\d+$/.test(props.size)) return `${props.size}px`
  return props.size
})

const pathData = computed(() => resolveIconPath(props.icon))
</script>
