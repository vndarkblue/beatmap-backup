<script setup lang="ts">
import { computed, useId } from 'vue';
import { CheckboxIndicator, CheckboxRoot } from 'reka-ui';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

interface Props {
  modelValue?: boolean | 'indeterminate';
  id?: string;
  label?: string;
  description?: string;
  disabled?: boolean;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  modelValue: false,
  id: undefined,
  label: undefined,
  description: undefined,
  disabled: false,
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: boolean | 'indeterminate'];
}>();

const autoId = useId();
const checkboxId = computed(() => props.id ?? autoId);
const descriptionId = computed(() => (props.description ? `${checkboxId.value}-desc` : undefined));
</script>

<template>
  <div :class="cn('flex items-start gap-2.5', disabled && 'opacity-50', props.class)">
    <CheckboxRoot
      :id="checkboxId"
      :model-value="modelValue"
      :disabled="disabled"
      :aria-describedby="descriptionId"
      :class="cn(
        'mt-0.5 flex h-[19px] w-[19px] shrink-0 cursor-pointer items-center justify-center rounded-[5px] border transition-colors duration-150',
        'border-border-strong bg-panel-elevated/70 text-white',
        'hover:border-accent-pink/70',
        'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink',
        'data-[state=checked]:border-accent-pink data-[state=checked]:bg-accent-pink',
        'data-[state=indeterminate]:border-accent-pink data-[state=indeterminate]:bg-accent-pink',
        'disabled:cursor-not-allowed',
      )"
      @update:model-value="emit('update:modelValue', $event)"
    >
      <CheckboxIndicator class="flex items-center justify-center text-white">
        <AppIcon :icon="modelValue === 'indeterminate' ? '$minus' : '$check'" :size="14" />
      </CheckboxIndicator>
    </CheckboxRoot>

    <div v-if="label || description" class="min-w-0 flex-1">
      <label
        v-if="label"
        :for="checkboxId"
        :class="cn(
          'block w-fit text-sm font-medium leading-snug text-ink select-none',
          !disabled && 'cursor-pointer',
        )"
      >
        {{ label }}
      </label>
      <p
        v-if="description"
        :id="descriptionId"
        class="mt-0.5 text-[0.8125rem] leading-relaxed text-ink-muted"
      >
        {{ description }}
      </p>
    </div>
  </div>
</template>
