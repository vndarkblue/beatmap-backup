<script setup lang="ts">
import { computed, useId } from 'vue';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

interface Props {
  modelValue?: string | number | null;
  id?: string;
  label?: string;
  placeholder?: string;
  type?: 'text' | 'password' | 'number' | 'search' | 'url' | 'email';
  hint?: string;
  error?: string | boolean;
  prependIcon?: string;
  appendIcon?: string;
  clearable?: boolean;
  clearLabel?: string;
  disabled?: boolean;
  readonly?: boolean;
  monospace?: boolean;
  autocomplete?: string;
  autocorrect?: 'on' | 'off';
  spellcheck?: boolean;
  min?: number | string;
  max?: number | string;
  step?: number | string;
  size?: 'sm' | 'md';
  lang?: string;
  inputClass?: string;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  modelValue: '',
  id: undefined,
  label: undefined,
  placeholder: undefined,
  type: 'text',
  hint: undefined,
  error: false,
  prependIcon: undefined,
  appendIcon: undefined,
  clearable: false,
  clearLabel: 'Clear',
  disabled: false,
  readonly: false,
  monospace: false,
  autocomplete: 'off',
  autocorrect: 'off',
  spellcheck: false,
  min: undefined,
  max: undefined,
  step: undefined,
  size: 'md',
  lang: undefined,
  inputClass: '',
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: string];
  clear: [];
  blur: [event: FocusEvent];
  focus: [event: FocusEvent];
}>();

defineSlots<{
  prepend?: () => unknown;
  append?: () => unknown;
  'append-outer'?: () => unknown;
}>();

const autoId = useId();
const inputId = computed(() => props.id ?? autoId);
const errorText = computed(() => (typeof props.error === 'string' && props.error.length > 0 ? props.error : ''));
const hasError = computed(() => Boolean(props.error));
const describedById = computed(() => (errorText.value || props.hint ? `${inputId.value}-desc` : undefined));
const displayValue = computed(() => (props.modelValue === null || props.modelValue === undefined ? '' : String(props.modelValue)));
const showClear = computed(() => props.clearable && !props.disabled && displayValue.value.length > 0);

function handleInput(event: Event) {
  const target = event.target as HTMLInputElement;
  emit('update:modelValue', target.value);
}

function handleClear() {
  emit('update:modelValue', '');
  emit('clear');
}
</script>

<template>
  <div :class="cn('flex min-w-0 flex-col gap-1.5', props.class)">
    <label
      v-if="label"
      :for="inputId"
      class="text-[0.8125rem] font-semibold tracking-[0.01em] text-ink-2"
    >
      {{ label }}
    </label>

    <div class="flex min-w-0 items-center gap-2">
      <div
        :class="cn(
          'relative flex min-w-0 flex-1 items-center gap-2 rounded-[0.4375rem] border px-3 transition-colors duration-150',
          size === 'sm' ? 'min-h-9' : 'min-h-10',
          readonly
            ? 'border-border-subtle bg-panel-muted/50 cursor-default'
            : 'border-border bg-canvas/70 dark:bg-panel-muted hover:border-border-strong focus-within:border-accent-pink focus-within:ring-2 focus-within:ring-accent-pink/15',
          hasError && 'border-danger focus-within:border-danger focus-within:ring-danger/15',
          disabled && 'opacity-50 pointer-events-none',
        )"
      >
        <slot name="prepend">
          <AppIcon
            v-if="prependIcon"
            :icon="prependIcon"
            :size="18"
            class="shrink-0 text-ink-muted"
          />
        </slot>

        <input
          :id="inputId"
          :type="type"
          :value="displayValue"
          :placeholder="placeholder"
          :disabled="disabled"
          :readonly="readonly"
          :autocomplete="autocomplete"
          :autocorrect="autocorrect"
          :spellcheck="spellcheck"
          :min="min"
          :max="max"
          :step="step"
          :lang="lang"
          :aria-invalid="hasError || undefined"
          :aria-describedby="describedById"
          :class="cn(
            'min-w-0 flex-1 bg-transparent py-1.5 text-ink placeholder:text-ink-muted focus:outline-none',
            size === 'sm' ? 'text-[0.8125rem]' : 'text-sm',
            readonly ? 'cursor-default select-text caret-transparent text-ink-2' : 'select-text',
            monospace && 'font-mono text-[0.8125rem]',
            type === 'number' && 'tabular-nums',
            inputClass,
          )"
          @input="handleInput"
          @focus="emit('focus', $event)"
          @blur="emit('blur', $event)"
        />

        <button
          v-if="showClear"
          type="button"
          :aria-label="clearLabel"
          :title="clearLabel"
          class="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
          @click="handleClear"
        >
          <AppIcon icon="$closeCircle" :size="16" />
        </button>

        <slot name="append">
          <AppIcon
            v-if="appendIcon"
            :icon="appendIcon"
            :size="18"
            class="shrink-0 text-ink-muted"
          />
        </slot>
      </div>

      <slot name="append-outer" />
    </div>

    <p
      v-if="errorText || hint"
      :id="describedById"
      :class="cn(
        'text-xs leading-snug',
        errorText ? 'font-medium text-danger' : 'text-ink-muted',
      )"
    >
      {{ errorText || hint }}
    </p>
  </div>
</template>
