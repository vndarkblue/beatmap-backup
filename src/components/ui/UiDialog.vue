<script setup lang="ts">
import { computed } from 'vue';
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from 'reka-ui';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

type DialogSize = 'sm' | 'md' | 'lg' | 'xl' | 'full';
type DialogIconVariant = 'neutral' | 'pink' | 'cyan' | 'warning' | 'danger' | 'success';

interface Props {
  open: boolean;
  title?: string;
  description?: string;
  icon?: string;
  iconVariant?: DialogIconVariant;
  size?: DialogSize;
  persistent?: boolean;
  hideCloseButton?: boolean;
  closeLabel?: string;
  contentClass?: string;
  bodyClass?: string;
}

const props = withDefaults(defineProps<Props>(), {
  title: undefined,
  description: undefined,
  icon: undefined,
  iconVariant: 'neutral',
  size: 'md',
  persistent: false,
  hideCloseButton: false,
  closeLabel: 'Close',
  contentClass: '',
  bodyClass: '',
});

const emit = defineEmits<{
  'update:open': [value: boolean];
  close: [];
}>();

const slots = defineSlots<{
  header?: () => unknown;
  default?: () => unknown;
  footer?: () => unknown;
}>();

const sizeClassMap: Record<DialogSize, string> = {
  sm: 'max-w-[400px]',
  md: 'max-w-[520px]',
  lg: 'max-w-[680px]',
  xl: 'max-w-[840px]',
  full: 'max-w-[960px]',
};

const iconToneClassMap: Record<DialogIconVariant, string> = {
  neutral: 'bg-panel-muted text-ink-2 border-border',
  pink: 'bg-accent-pink-soft text-accent-pink border-accent-pink/25',
  cyan: 'bg-accent-cyan-soft text-accent-cyan border-accent-cyan/25',
  warning: 'bg-warning-soft text-warning border-warning/30',
  danger: 'bg-danger-soft text-danger border-danger/30',
  success: 'bg-accent-green-soft text-accent-green border-accent-green/30',
};

const showHeader = computed(() => Boolean(slots.header || props.title || props.description || !props.hideCloseButton));

function handleOpenChange(next: boolean) {
  emit('update:open', next);
  if (!next) {
    emit('close');
  }
}

function handleBlockedOutside(event: Event) {
  if (props.persistent) {
    event.preventDefault();
  }
}
</script>

<template>
  <DialogRoot :open="open" @update:open="handleOpenChange">
    <DialogPortal>
      <DialogOverlay
        class="fixed inset-x-0 top-[38px] bottom-0 z-[2400] bg-black/50 dark:bg-black/65 overscroll-contain transition-opacity duration-150"
      />
      <DialogContent
        :class="cn(
          'fixed left-1/2 top-[calc(19px+50%)] -translate-x-1/2 -translate-y-1/2 z-[2450]',
          'flex w-[calc(100vw-2rem)] max-h-[calc(100vh-38px-2rem)] flex-col overflow-hidden',
          'rounded-xl border border-border bg-panel text-ink shadow-xl overscroll-contain',
          'focus:outline-none',
          sizeClassMap[size],
          contentClass,
        )"
        @escape-key-down="handleBlockedOutside"
        @pointer-down-outside="handleBlockedOutside"
        @interact-outside="handleBlockedOutside"
      >
        <div
          v-if="showHeader"
          class="flex shrink-0 items-start justify-between gap-3 border-b border-border-subtle px-5 py-4"
        >
          <slot name="header">
            <div class="flex min-w-0 items-start gap-3">
              <div
                v-if="icon"
                :class="cn(
                  'mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border',
                  iconToneClassMap[iconVariant],
                )"
              >
                <AppIcon :icon="icon" :size="18" />
              </div>
              <div class="min-w-0 flex-1">
                <DialogTitle v-if="title" class="text-base font-bold leading-snug text-ink">
                  {{ title }}
                </DialogTitle>
                <DialogDescription v-if="description" class="mt-1 text-sm leading-relaxed text-ink-2">
                  {{ description }}
                </DialogDescription>
              </div>
            </div>
          </slot>

          <DialogClose
            v-if="!hideCloseButton && !persistent"
            type="button"
            :aria-label="closeLabel"
            class="inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-pink"
          >
            <AppIcon icon="$close" :size="17" />
          </DialogClose>
        </div>

        <div :class="cn('min-h-0 flex-1 overflow-y-auto overscroll-contain px-5 py-4', bodyClass)">
          <slot />
        </div>

        <div
          v-if="slots.footer"
          class="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-border-subtle bg-panel-muted/40 px-5 py-3"
        >
          <slot name="footer" />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
