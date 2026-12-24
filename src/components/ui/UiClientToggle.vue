<template>
  <button
    type="button"
    :role="mode"
    :aria-checked="modelValue"
    :aria-label="label"
    :disabled="disabled"
    :class="[
      'group relative flex min-h-12 min-w-0 items-center justify-between gap-2 rounded-[0.5rem] border px-2.5 py-2 text-left transition-colors duration-150 select-none',
      isStable
        ? 'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-stable'
        : 'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink',
      disabled
        ? 'cursor-not-allowed border-border bg-panel-muted/50 opacity-65'
        : active
          ? isStable
            ? 'cursor-pointer border-accent-stable/55 bg-accent-stable-soft/45 active:scale-[0.98]'
            : 'cursor-pointer border-accent-pink/50 bg-accent-pink-soft/35 active:scale-[0.98]'
          : 'cursor-pointer border-border bg-panel-muted/45 hover:border-border-strong hover:bg-panel-hover active:scale-[0.98]',
    ]"
    @click="$emit('update:modelValue', !modelValue)"
  >
    <div class="flex min-w-0 flex-1 items-center gap-2">
      <span
        aria-hidden="true"
        :class="[
          'flex h-8 w-8 shrink-0 items-center justify-center rounded-[0.375rem] transition-colors duration-150',
          active
            ? isStable
              ? 'bg-accent-stable/18 text-accent-stable'
              : 'bg-accent-pink/18 text-accent-pink'
            : 'bg-panel-hover text-ink-muted group-hover:text-ink-2',
        ]"
      >
        <AppIcon icon="$musicBoxMultiple" :size="17" />
      </span>
      <div class="flex min-w-0 flex-col justify-center">
        <div class="truncate text-sm font-semibold leading-tight text-ink">
          {{ label }}
        </div>
        <div
          v-if="subtitle"
          class="mt-0.5 truncate text-xs leading-tight text-ink-2"
        >
          {{ subtitle }}
        </div>
      </div>
    </div>

    <span
      v-if="!disabled"
      aria-hidden="true"
      :class="[
        'flex h-4 w-4 shrink-0 items-center justify-center border transition-colors',
        mode === 'radio' ? 'rounded-full' : 'rounded-[4px]',
        active
          ? isStable
            ? 'border-accent-stable bg-accent-stable text-white [.theme-dark_&]:text-zinc-950'
            : 'border-accent-pink bg-accent-pink text-white'
          : 'border-border-strong bg-transparent text-transparent',
      ]"
    >
      <AppIcon v-if="active" icon="$check" :size="11" />
    </span>
  </button>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import AppIcon from './AppIcon.vue'

const props = withDefaults(
  defineProps<{
    client: 'stable' | 'lazer'
    modelValue: boolean
    label: string
    disabled?: boolean
    subtitle?: string
    mode?: 'checkbox' | 'radio'
  }>(),
  { disabled: false, subtitle: undefined, mode: 'checkbox' }
)

defineEmits<{ (e: 'update:modelValue', val: boolean): void }>()

const isStable = computed(() => props.client === 'stable')
const active = computed(() => props.modelValue && !props.disabled)
</script>
