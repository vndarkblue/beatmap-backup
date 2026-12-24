<script setup lang="ts">
import { computed, useId } from 'vue';
import { RadioGroupIndicator, RadioGroupItem, RadioGroupRoot } from 'reka-ui';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

export interface UiRadioOption {
  value: string | number;
  label: string;
  description?: string;
  disabled?: boolean;
  icon?: string;
  [key: string]: unknown;
}

interface Props {
  modelValue?: string | number | null;
  options: ReadonlyArray<UiRadioOption>;
  orientation?: 'vertical' | 'horizontal';
  variant?: 'list' | 'cards';
  disabled?: boolean;
  name?: string;
  ariaLabel?: string;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  modelValue: null,
  orientation: 'vertical',
  variant: 'list',
  disabled: false,
  name: undefined,
  ariaLabel: undefined,
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: string | number];
}>();

const slots = defineSlots<{
  option?: (props: { option: UiRadioOption; checked: boolean }) => unknown;
}>();

const groupId = useId();

const selectedKey = computed(() =>
  props.modelValue === null || props.modelValue === undefined ? undefined : String(props.modelValue),
);

function handleValueChange(nextKey: unknown) {
  if (nextKey === null || nextKey === undefined) return;
  const keyStr = String(nextKey);
  const match = props.options.find((opt) => String(opt.value) === keyStr);
  if (match) {
    emit('update:modelValue', match.value);
  }
}
</script>

<template>
  <RadioGroupRoot
    :model-value="selectedKey"
    :orientation="orientation"
    :disabled="disabled"
    :name="name"
    :aria-label="ariaLabel"
    :class="cn(
      'flex gap-2',
      orientation === 'horizontal' ? 'flex-row flex-wrap' : 'flex-col',
      props.class,
    )"
    @update:model-value="handleValueChange"
  >
    <label
      v-for="(option, index) in options"
      :key="String(option.value)"
      :for="`${groupId}-${index}`"
      :class="cn(
        'group flex min-w-0 items-start gap-2.5 transition-colors duration-150 select-none',
        variant === 'list' && 'w-fit',
        option.disabled || disabled ? 'cursor-not-allowed opacity-50' : 'cursor-pointer',
        variant === 'cards' && [
          'rounded-[8px] border px-3 py-2.5',
          String(option.value) === selectedKey
            ? 'border-border-strong bg-panel-muted/80'
            : 'border-border bg-transparent hover:border-border-strong/80 hover:bg-panel-hover',
        ],
      )"
    >
      <RadioGroupItem
        :id="`${groupId}-${index}`"
        :value="String(option.value)"
        :disabled="Boolean(option.disabled || disabled)"
        class="mt-0.5 flex h-[19px] w-[19px] shrink-0 items-center justify-center rounded-full border border-border-strong bg-panel-muted/45 transition-colors data-[state=checked]:border-accent-pink focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink"
      >
        <RadioGroupIndicator class="flex h-2.5 w-2.5 rounded-full bg-accent-pink" />
      </RadioGroupItem>

      <div class="min-w-0 flex-1">
        <slot
          v-if="slots.option"
          name="option"
          :option="option"
          :checked="String(option.value) === selectedKey"
        />
        <template v-else>
          <div class="flex min-w-0 items-center gap-1.5">
            <AppIcon
              v-if="option.icon"
              :icon="option.icon"
              :size="16"
              class="shrink-0 text-ink-2"
            />
            <span class="truncate text-sm font-semibold text-ink">{{ option.label }}</span>
          </div>
          <p v-if="option.description" class="mt-0.5 text-[0.8125rem] leading-relaxed text-ink-muted">
            {{ option.description }}
          </p>
        </template>
      </div>
    </label>
  </RadioGroupRoot>
</template>
