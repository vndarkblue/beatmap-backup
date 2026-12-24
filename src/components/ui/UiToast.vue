<script setup lang="ts">
import { onBeforeUnmount, watch } from 'vue';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

type ToastVariant = 'info' | 'success' | 'warning' | 'danger';

interface Props {
  open: boolean;
  message: string;
  variant?: ToastVariant;
  timeout?: number;
  actionLabel?: string;
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'info',
  timeout: 5000,
  actionLabel: 'Dismiss',
});

const emit = defineEmits<{
  'update:open': [value: boolean];
  action: [];
}>();

let timer: ReturnType<typeof setTimeout> | null = null;

function clearTimer() {
  if (timer !== null) {
    clearTimeout(timer);
    timer = null;
  }
}

function scheduleClose() {
  clearTimer();
  if (props.open && props.timeout > 0) {
    timer = setTimeout(() => {
      emit('update:open', false);
    }, props.timeout);
  }
}

watch(
  () => [props.open, props.message, props.timeout] as const,
  () => {
    scheduleClose();
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  clearTimer();
});

const iconMap: Record<ToastVariant, string> = {
  info: '$informationOutline',
  success: '$checkCircleOutline',
  warning: '$alertOutline',
  danger: '$alertCircle',
};

const toneClassMap: Record<ToastVariant, string> = {
  info: 'border-accent-cyan/40 bg-panel-elevated text-ink',
  success: 'border-accent-green/40 bg-panel-elevated text-ink',
  warning: 'border-warning/40 bg-panel-elevated text-ink',
  danger: 'border-danger/45 bg-panel-elevated text-ink',
};

const iconToneMap: Record<ToastVariant, string> = {
  info: 'text-accent-cyan',
  success: 'text-accent-green',
  warning: 'text-warning',
  danger: 'text-danger',
};

function handleAction() {
  clearTimer();
  emit('action');
  emit('update:open', false);
}
</script>

<template>
  <Teleport to="body">
    <Transition
      enter-active-class="transition duration-150 ease-out"
      enter-from-class="opacity-0 translate-y-2"
      enter-to-class="opacity-100 translate-y-0"
      leave-active-class="transition duration-120 ease-in"
      leave-from-class="opacity-100 translate-y-0"
      leave-to-class="opacity-0 translate-y-2"
    >
      <div
        v-if="open && message"
        :role="variant === 'danger' ? 'alert' : 'status'"
        :aria-live="variant === 'danger' ? 'assertive' : 'polite'"
        :class="cn(
          'fixed bottom-4 left-1/2 z-[2550] flex max-w-[min(540px,calc(100vw-2rem))] -translate-x-1/2 items-center gap-2.5 rounded-xl border px-3.5 py-2.5 shadow-lg',
          toneClassMap[variant],
        )"
        @mouseenter="clearTimer"
        @mouseleave="scheduleClose"
      >
        <AppIcon :icon="iconMap[variant]" :size="19" :class="cn('shrink-0', iconToneMap[variant])" />
        <p class="min-w-0 flex-1 text-sm font-medium leading-snug text-ink">
          {{ message }}
        </p>
        <button
          type="button"
          class="shrink-0 cursor-pointer rounded-md px-2.5 py-1 text-[0.8125rem] font-semibold text-ink-2 transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
          @click="handleAction"
        >
          {{ actionLabel }}
        </button>
      </div>
    </Transition>
  </Teleport>
</template>
