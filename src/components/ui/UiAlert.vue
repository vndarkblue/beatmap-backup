<template>
  <div
    :role="variant === 'danger' ? 'alert' : 'status'"
    :class="
      cn(
        'flex items-start gap-2.5 rounded-[0.5rem] border text-left',
        compact ? 'px-3.5 py-2.5 text-[0.8125rem]' : 'px-4 py-3 text-sm',
        variantClass,
        props.class
      )
    "
  >
    <AppIcon :icon="resolvedIcon" :size="compact ? 17 : 19" class="mt-0.5 shrink-0" />
    <div class="flex-1 min-w-0 select-text leading-relaxed">
      <div v-if="title" class="mb-0.5 font-semibold text-ink">
        {{ title }}
      </div>
      <slot />
    </div>
    <div v-if="$slots.actions || closable" class="shrink-0 flex items-center gap-1.5">
      <slot name="actions" />
      <button
        v-if="closable"
        type="button"
        :aria-label="closeLabel"
        class="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
        @click="emit('close')"
      >
        <AppIcon icon="$close" :size="14" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import AppIcon from './AppIcon.vue'
import { cn } from '@/utils/cn'

export type UiAlertVariant = 'info' | 'success' | 'warning' | 'danger'

const props = withDefaults(
  defineProps<{
    variant?: UiAlertVariant
    title?: string
    icon?: string
    compact?: boolean
    closable?: boolean
    closeLabel?: string
    class?: string
  }>(),
  {
    variant: 'info',
    title: undefined,
    compact: false,
    closable: false,
    closeLabel: 'Close'
  }
)

const emit = defineEmits<{
  close: []
}>()

const resolvedIcon = computed(() => {
  if (props.icon) return props.icon
  switch (props.variant) {
    case 'success':
      return '$checkCircle'
    case 'warning':
      return '$alert'
    case 'danger':
      return '$alertCircle'
    default:
      return '$informationOutline'
  }
})

const variantClass = computed(() => {
  switch (props.variant) {
    case 'success':
      return 'bg-accent-green-soft border-accent-green/25 text-ink [&_svg]:text-accent-green'
    case 'warning':
      return 'bg-warning-soft border-warning/30 text-ink [&_svg]:text-warning'
    case 'danger':
      return 'bg-danger-soft border-danger/30 text-ink [&_svg]:text-danger'
    default:
      return 'bg-accent-cyan-soft border-accent-cyan/25 text-ink [&_svg]:text-accent-cyan'
  }
})
</script>
