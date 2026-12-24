<template>
  <span
    :class="
      cn(
        'inline-flex items-center gap-1.5 font-medium tabular-nums rounded-md border whitespace-nowrap select-none leading-none',
        variantClass,
        sizeClass,
        props.class
      )
    "
  >
    <AppIcon v-if="icon" :icon="icon" :size="iconSize" />
    <slot />
  </span>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import AppIcon from './AppIcon.vue'
import { cn } from '@/utils/cn'

export type UiBadgeVariant = 'neutral' | 'pink' | 'stable' | 'cyan' | 'green' | 'warning' | 'danger' | 'outline' | 'pink-solid'

const props = withDefaults(
  defineProps<{
    variant?: UiBadgeVariant
    size?: 'xs' | 'sm'
    icon?: string
    class?: string
  }>(),
  {
    variant: 'neutral',
    size: 'sm'
  }
)

const variantClass = computed(() => {
  switch (props.variant) {
    case 'pink-solid':
      return 'bg-accent-pink text-white border-transparent font-semibold'
    case 'pink':
      return 'bg-accent-pink-soft text-accent-pink border-accent-pink/25'
    case 'stable':
      return 'bg-accent-stable-soft text-accent-stable border-accent-stable/25'
    case 'cyan':
      return 'bg-accent-cyan-soft text-accent-cyan border-accent-cyan/25'
    case 'green':
      return 'bg-accent-green-soft text-accent-green border-accent-green/25'
    case 'warning':
      return 'bg-warning-soft text-warning border-warning/25'
    case 'danger':
      return 'bg-danger-soft text-danger border-danger/25'
    case 'outline':
      return 'bg-transparent text-ink-2 border-border-strong'
    default:
      return 'bg-panel-muted text-ink-2 border-border'
  }
})

const sizeClass = computed(() =>
  props.size === 'xs' ? 'h-6 px-2 text-xs' : 'h-6.5 px-2.5 text-[0.8125rem]'
)

const iconSize = computed(() => (props.size === 'xs' ? 13 : 15))
</script>
