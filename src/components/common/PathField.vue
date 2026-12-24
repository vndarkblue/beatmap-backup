<template>
  <UiInput
    :model-value="modelValue"
    :label="label"
    :prepend-icon="prependIcon"
    :readonly="readonly"
    :clearable="clearable"
    :disabled="disabled"
    :placeholder="placeholder"
    :lang="lang"
    :error="validationError"
    monospace
    :class="cn('view-field', fieldClass)"
    @update:model-value="onUpdate"
    @clear="onClear"
  >
    <template #append-outer>
      <UiButton
        variant="outline"
        size="md"
        icon-only
        :icon="appendIcon"
        :title="computedBrowseTitle"
        :aria-label="computedBrowseTitle"
        :disabled="disabled"
        @click="emit('browse')"
      />
    </template>
  </UiInput>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import UiButton from '@/components/ui/UiButton.vue';
import UiInput from '@/components/ui/UiInput.vue';
import { cn } from '@/utils/cn';

export type PathFieldRule = (value: string) => boolean | string;
type FieldMode = 'file' | 'directory';

const props = withDefaults(
  defineProps<{
    modelValue: string;
    label: string;
    mode: FieldMode;
    browseTitle?: string;
    readonly?: boolean;
    clearable?: boolean;
    disabled?: boolean;
    lang?: string;
    rules?: PathFieldRule[];
    fieldClass?: string | string[] | Record<string, boolean>;
    placeholder?: string;
  }>(),
  {
    browseTitle: undefined,
    readonly: true,
    clearable: false,
    disabled: false,
    lang: undefined,
    rules: undefined,
    fieldClass: '',
    placeholder: undefined,
  },
);

const emit = defineEmits<{
  'update:modelValue': [value: string];
  browse: [];
  clear: [];
}>();

const prependIcon = computed(() => (props.mode === 'file' ? '$fileDocument' : '$folder'));
const appendIcon = computed(() => (props.mode === 'file' ? '$fileSearch' : '$folderOpen'));
const computedBrowseTitle = computed(() => props.browseTitle ?? props.label);

const validationError = computed<string | boolean>(() => {
  if (!props.rules || props.rules.length === 0) return false;
  for (const rule of props.rules) {
    const res = rule(props.modelValue);
    if (res !== true) {
      return typeof res === 'string' ? res : true;
    }
  }
  return false;
});

const onUpdate = (value: string): void => {
  emit('update:modelValue', value);
};

const onClear = (): void => {
  emit('clear');
};
</script>
