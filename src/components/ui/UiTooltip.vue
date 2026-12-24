<script setup lang="ts">
import { computed } from 'vue';
import {
  TooltipArrow,
  TooltipContent,
  TooltipPortal,
  TooltipProvider,
  TooltipRoot,
  TooltipTrigger,
  injectTooltipProviderContext,
} from 'reka-ui';
import { cn } from '@/utils/cn';

defineOptions({
  inheritAttrs: false,
});

interface Props {
  text?: string;
  side?: 'top' | 'right' | 'bottom' | 'left';
  align?: 'start' | 'center' | 'end';
  sideOffset?: number;
  delayDuration?: number;
  disabled?: boolean;
  contentClass?: string;
}

const props = withDefaults(defineProps<Props>(), {
  text: '',
  side: 'top',
  align: 'center',
  sideOffset: 6,
  delayDuration: 350,
  disabled: false,
  contentClass: '',
});

const slots = defineSlots<{
  default?: () => unknown;
  content?: () => unknown;
}>();

const hasProvider = injectTooltipProviderContext(null) !== null;
const isActive = computed(() => !props.disabled && (Boolean(props.text) || Boolean(slots.content)));
</script>

<template>
  <slot v-if="!isActive" />

  <TooltipProvider v-else-if="!hasProvider" :delay-duration="delayDuration">
    <TooltipRoot :delay-duration="delayDuration">
      <TooltipTrigger as-child>
        <slot />
      </TooltipTrigger>
      <TooltipPortal>
        <TooltipContent
          :side="side"
          :align="align"
          :side-offset="sideOffset"
          :class="cn(
            'z-[2600] max-w-[280px] rounded-md border border-border bg-panel-elevated px-2.5 py-1.5 text-xs font-medium leading-snug text-ink shadow-md select-none pointer-events-none',
            contentClass,
          )"
        >
          <slot name="content">{{ text }}</slot>
          <TooltipArrow class="bg-panel-elevated" :width="8" :height="4" />
        </TooltipContent>
      </TooltipPortal>
    </TooltipRoot>
  </TooltipProvider>

  <TooltipRoot v-else :delay-duration="delayDuration">
    <TooltipTrigger as-child>
      <slot />
    </TooltipTrigger>
    <TooltipPortal>
      <TooltipContent
        :side="side"
        :align="align"
        :side-offset="sideOffset"
        :class="cn(
          'z-[2600] max-w-[280px] rounded-md border border-border bg-panel-elevated px-2.5 py-1.5 text-xs font-medium leading-snug text-ink shadow-md select-none pointer-events-none',
          contentClass,
        )"
      >
        <slot name="content">{{ text }}</slot>
        <TooltipArrow class="bg-panel-elevated" :width="8" :height="4" />
      </TooltipContent>
    </TooltipPortal>
  </TooltipRoot>
</template>
