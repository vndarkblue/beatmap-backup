<template>
  <button
    :type="type"
    :disabled="disabled || loading"
    :aria-busy="loading || undefined"
    :class="
      cn(
        'ui-btn relative inline-flex items-center justify-center gap-1.5 font-semibold rounded-[7px] whitespace-nowrap select-none overflow-hidden transition-[background-color,border-color,color,transform,opacity] duration-150 ease-out',
        'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink',
        'disabled:opacity-45 disabled:pointer-events-none active:scale-[0.98] cursor-pointer',
        variantClass,
        sizeClass,
        block && 'w-full',
        props.class
      )
    "
  >
    <span aria-hidden="true" class="ui-btn-hold-fill pointer-events-none absolute inset-0" />

    <UiSpinner v-if="loading" :size="iconSize" class="relative z-[1]" />
    <AppIcon
      v-else-if="icon || prependIcon"
      :icon="icon || prependIcon"
      :size="iconSize"
      class="relative z-[1]"
    />

    <span v-if="!iconOnly && $slots.default" class="relative z-[1] inline-flex items-center gap-1.5">
      <slot />
    </span>

    <AppIcon
      v-if="appendIcon && !iconOnly && !loading"
      :icon="appendIcon"
      :size="iconSize"
      class="relative z-[1]"
    />
  </button>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import AppIcon from './AppIcon.vue'
import UiSpinner from './UiSpinner.vue'
import { cn } from '@/utils/cn'

export type UiButtonVariant = 'primary' | 'secondary' | 'tonal' | 'stable' | 'stable-tonal' | 'outline' | 'ghost' | 'danger' | 'danger-tonal'
export type UiButtonSize = 'xs' | 'sm' | 'md' | 'lg'

const props = withDefaults(
  defineProps<{
    variant?: UiButtonVariant
    size?: UiButtonSize
    type?: 'button' | 'submit' | 'reset'
    disabled?: boolean
    loading?: boolean
    block?: boolean
    iconOnly?: boolean
    icon?: string
    prependIcon?: string
    appendIcon?: string
    class?: string
  }>(),
  {
    variant: 'primary',
    size: 'md',
    type: 'button',
    disabled: false,
    loading: false,
    block: false,
    iconOnly: false
  }
)

const variantClass = computed(() => {
  switch (props.variant) {
    case 'primary':
      return 'bg-accent-pink text-white border border-transparent shadow-[inset_0_1px_0_rgba(255,255,255,0.18)] hover:bg-accent-pink-hover disabled:opacity-100 disabled:bg-panel-elevated disabled:text-ink-muted disabled:border-border disabled:shadow-none'
    case 'secondary':
      return 'bg-accent-cyan-soft text-accent-cyan border border-accent-cyan/25 hover:bg-accent-cyan/20'
    case 'tonal':
      return 'bg-accent-pink-soft text-accent-pink border border-accent-pink/25 hover:bg-accent-pink/22'
    case 'stable':
      return 'bg-accent-stable text-white [.theme-dark_&]:text-zinc-950 border border-transparent hover:brightness-110'
    case 'stable-tonal':
      return 'bg-accent-stable-soft text-accent-stable border border-accent-stable/25 hover:bg-accent-stable/22'
    case 'outline':
      return 'bg-panel text-ink border border-border-strong/80 hover:bg-panel-hover'
    case 'ghost':
      return 'bg-transparent text-ink-2 border border-transparent hover:bg-panel-hover hover:text-ink'
    case 'danger':
      return 'bg-danger text-white border border-transparent hover:brightness-110'
    case 'danger-tonal':
      return 'bg-danger-soft text-danger border border-danger/25 hover:bg-danger/22'
  }
  return ''
})

const sizeClass = computed(() => {
  if (props.iconOnly) {
    switch (props.size) {
      case 'xs':
        return 'h-8 w-8 p-0 text-xs'
      case 'sm':
        return 'h-9 w-9 p-0 text-[0.8125rem]'
      case 'lg':
        return 'h-11 w-11 p-0 text-[0.9375rem]'
      default:
        return 'h-10 w-10 p-0 text-sm'
    }
  }
  switch (props.size) {
    case 'xs':
      return 'h-8 px-2.5 text-xs'
    case 'sm':
      return 'h-9 px-3.5 text-[0.8125rem]'
    case 'lg':
      return 'h-11 px-5 text-[0.9375rem]'
    default:
      return 'h-10 px-4 text-sm'
  }
})

const iconSize = computed(() => {
  switch (props.size) {
    case 'xs':
      return 15
    case 'sm':
      return 17
    case 'lg':
      return 20
    default:
      return 18
  }
})
</script>

<style scoped>
.ui-btn-hold-fill {
  background: linear-gradient(
    to right,
    color-mix(in srgb, currentColor 24%, transparent) var(--hold-progress, 0%),
    transparent var(--hold-progress, 0%)
  );
}
</style>
