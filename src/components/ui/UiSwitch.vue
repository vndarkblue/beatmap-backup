<script setup lang="ts">
import { computed, useId } from 'vue';
import { SwitchRoot, SwitchThumb } from 'reka-ui';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

interface Props {
  modelValue?: boolean;
  id?: string;
  label?: string;
  description?: string;
  disabled?: boolean;
  size?: 'sm' | 'md';
  labelPosition?: 'left' | 'right';
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  modelValue: false,
  id: undefined,
  label: undefined,
  description: undefined,
  disabled: false,
  size: 'md',
  labelPosition: 'right',
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: boolean];
}>();

const autoId = useId();
const switchId = computed(() => props.id ?? autoId);
const descriptionId = computed(() => (props.description ? `${switchId.value}-desc` : undefined));
</script>

<template>
  <div
    :class="cn(
      'flex items-start gap-3',
      labelPosition === 'left' && 'justify-between',
      disabled && 'opacity-50',
      props.class,
    )"
  >
    <SwitchRoot
      :id="switchId"
      :model-value="Boolean(modelValue)"
      :disabled="disabled"
      :aria-describedby="descriptionId"
      :class="cn(
        'relative inline-flex shrink-0 cursor-pointer items-center rounded-full border transition-colors duration-150',
        'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink',
        'disabled:cursor-not-allowed',
        labelPosition === 'left' && 'order-2 mt-0.5',
        labelPosition === 'right' && 'mt-0.5',
        size === 'sm' ? 'h-5 w-9' : 'h-5.5 w-10',
        modelValue
          ? 'border-accent-pink bg-accent-pink'
          : 'border-border-strong bg-panel-hover',
      )"
      @update:model-value="emit('update:modelValue', Boolean($event))"
    >
      <SwitchThumb
        :class="cn(
          'pointer-events-none block rounded-full bg-white shadow-xs transition-transform duration-150',
          size === 'sm' ? 'h-4 w-4' : 'h-4.5 w-4.5',
          modelValue
            ? (size === 'sm' ? 'translate-x-[16px]' : 'translate-x-[18px]')
            : 'translate-x-[1px]',
        )"
      />
    </SwitchRoot>

    <div
      v-if="label || description"
      :class="cn('min-w-0 flex-1', labelPosition === 'left' && 'order-1')"
    >
      <label
        v-if="label"
        :for="switchId"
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
