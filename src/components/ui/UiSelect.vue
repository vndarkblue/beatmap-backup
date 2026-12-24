<script setup lang="ts">
import { computed, useId } from 'vue';
import {
  SelectContent,
  SelectItem,
  SelectItemIndicator,
  SelectItemText,
  SelectPortal,
  SelectRoot,
  SelectTrigger,
  SelectValue,
  SelectViewport,
} from 'reka-ui';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

export interface UiSelectOption {
  value: string | number;
  label?: string;
  title?: string;
  subtitle?: string;
  description?: string;
  disabled?: boolean;
  [key: string]: unknown;
}

type RawSelectItem = string | number | UiSelectOption;

interface NormalizedOption {
  key: string;
  value: string | number;
  label: string;
  subtitle?: string;
  disabled: boolean;
  raw: UiSelectOption;
}

interface Props {
  modelValue?: string | number | null;
  items: ReadonlyArray<RawSelectItem>;
  id?: string;
  label?: string;
  ariaLabel?: string;
  placeholder?: string;
  hint?: string;
  error?: string | boolean;
  disabled?: boolean;
  size?: 'sm' | 'md';
  triggerClass?: string;
  contentClass?: string;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  modelValue: null,
  id: undefined,
  label: undefined,
  ariaLabel: undefined,
  placeholder: 'Select…',
  hint: undefined,
  error: false,
  disabled: false,
  size: 'md',
  triggerClass: '',
  contentClass: '',
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [value: string | number];
}>();

const slots = defineSlots<{
  selection?: (props: { item: NormalizedOption | undefined; value: string | number | null }) => unknown;
  item?: (props: { item: NormalizedOption; selected: boolean }) => unknown;
}>();

const autoId = useId();
const selectId = computed(() => props.id ?? autoId);
const errorText = computed(() => (typeof props.error === 'string' && props.error.length > 0 ? props.error : ''));
const hasError = computed(() => Boolean(props.error));
const describedById = computed(() => (errorText.value || props.hint ? `${selectId.value}-desc` : undefined));

const normalizedItems = computed<NormalizedOption[]>(() =>
  props.items.map((item) => {
    if (typeof item === 'string' || typeof item === 'number') {
      return {
        key: String(item),
        value: item,
        label: String(item),
        disabled: false,
        raw: { value: item, label: String(item) },
      };
    }

    const label = String(item.label ?? item.title ?? item.value);
    const subtitle = item.subtitle ?? item.description;
    return {
      key: String(item.value),
      value: item.value,
      label,
      subtitle: typeof subtitle === 'string' && subtitle.length > 0 ? subtitle : undefined,
      disabled: Boolean(item.disabled),
      raw: item,
    };
  }),
);

const selectedKey = computed(() =>
  props.modelValue === null || props.modelValue === undefined ? undefined : String(props.modelValue),
);

const selectedOption = computed(() =>
  normalizedItems.value.find((item) => item.key === selectedKey.value),
);

function handleValueChange(nextKey: unknown) {
  if (nextKey === null || nextKey === undefined) return;
  const keyStr = String(nextKey);
  const match = normalizedItems.value.find((item) => item.key === keyStr);
  if (match) {
    emit('update:modelValue', match.value);
  }
}
</script>

<template>
  <div :class="cn('flex min-w-0 flex-col gap-1.5', props.class)">
    <label
      v-if="label"
      :for="selectId"
      class="text-[0.8125rem] font-semibold tracking-[0.01em] text-ink-2"
    >
      {{ label }}
    </label>

    <SelectRoot
      :model-value="selectedKey"
      :disabled="disabled"
      @update:model-value="handleValueChange"
    >
      <SelectTrigger
        :id="selectId"
        :aria-label="ariaLabel"
        :aria-invalid="hasError || undefined"
        :aria-describedby="describedById"
        :class="cn(
          'flex w-full min-w-0 cursor-pointer items-center justify-between gap-2 rounded-[0.4375rem] border border-border bg-panel-muted/45 text-left text-sm text-ink transition-colors duration-150',
          'hover:border-border-strong focus-visible:border-accent-pink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-pink/15',
          'disabled:cursor-not-allowed disabled:opacity-50',
          size === 'sm' ? 'h-9 px-3 text-[0.8125rem]' : 'h-10 px-3.5 text-sm',
          hasError && 'border-danger focus-visible:border-danger focus-visible:ring-danger/15',
          triggerClass,
        )"
      >
        <div class="min-w-0 flex-1 truncate">
          <slot v-if="slots.selection" name="selection" :item="selectedOption" :value="modelValue" />
          <SelectValue v-else :placeholder="placeholder" class="truncate" />
        </div>
        <AppIcon icon="$chevronDown" :size="17" class="shrink-0 text-ink-muted" />
      </SelectTrigger>

      <SelectPortal>
        <SelectContent
          position="popper"
          :side-offset="4"
          :body-lock="false"
          :class="cn(
            'z-[2650] min-w-[var(--reka-select-trigger-width)] max-w-[min(420px,calc(100vw-2rem))] overflow-hidden rounded-lg border border-border bg-panel-elevated text-ink shadow-lg',
            contentClass,
          )"
        >
          <SelectViewport class="max-h-[280px] overflow-y-auto p-1">
            <SelectItem
              v-for="item in normalizedItems"
              :key="item.key"
              :value="item.key"
              :disabled="item.disabled"
              class="relative flex cursor-pointer items-center justify-between gap-2 rounded-md px-3 py-2 text-sm text-ink outline-none select-none transition-colors data-[highlighted]:bg-panel-hover data-[state=checked]:bg-accent-pink-soft data-[state=checked]:text-accent-pink data-[disabled]:pointer-events-none data-[disabled]:opacity-45"
            >
              <div class="min-w-0 flex-1">
                <slot
                  v-if="slots.item"
                  name="item"
                  :item="item"
                  :selected="item.key === selectedKey"
                />
                <template v-else>
                  <SelectItemText class="block truncate font-medium">{{ item.label }}</SelectItemText>
                  <span v-if="item.subtitle" class="mt-0.5 block truncate text-xs text-ink-muted">
                    {{ item.subtitle }}
                  </span>
                </template>
              </div>
              <SelectItemIndicator class="flex shrink-0 items-center text-accent-pink">
                <AppIcon icon="$check" :size="16" />
              </SelectItemIndicator>
            </SelectItem>
          </SelectViewport>
        </SelectContent>
      </SelectPortal>
    </SelectRoot>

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
