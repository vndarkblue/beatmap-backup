<script setup lang="ts">
import {
  PaginationEllipsis,
  PaginationList,
  PaginationListItem,
  PaginationNext,
  PaginationPrev,
  PaginationRoot,
} from 'reka-ui';
import AppIcon from './AppIcon.vue';
import { cn } from '@/utils/cn';

interface Props {
  modelValue: number;
  totalPages: number;
  siblingCount?: number;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  siblingCount: 1,
  class: '',
});

const emit = defineEmits<{
  'update:modelValue': [page: number];
}>();
</script>

<template>
  <PaginationRoot
    v-if="totalPages > 1"
    :page="modelValue"
    :total="totalPages"
    :items-per-page="1"
    :sibling-count="siblingCount"
    show-edges
    :class="cn('inline-flex items-center', props.class)"
    @update:page="emit('update:modelValue', $event)"
  >
    <PaginationList v-slot="{ items }" class="flex items-center gap-1">
      <PaginationPrev
        class="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-lg border border-border-subtle bg-panel-elevated/60 text-ink-2 transition-colors hover:border-border-strong hover:bg-panel-hover hover:text-ink disabled:cursor-not-allowed disabled:opacity-40"
      >
        <AppIcon icon="$chevronLeft" :size="17" />
      </PaginationPrev>

      <template v-for="(item, index) in items" :key="item.type === 'page' ? `page-${item.value}` : `ellipsis-${index}`">
        <PaginationListItem
          v-if="item.type === 'page'"
          :value="item.value"
          :class="cn(
            'inline-flex h-9 min-w-9 cursor-pointer items-center justify-center rounded-lg border px-2.5 text-[0.8125rem] font-semibold tabular-nums transition-colors',
            item.value === modelValue
              ? 'border-accent-pink bg-accent-pink text-white shadow-sm'
              : 'border-border-subtle bg-panel-elevated/40 text-ink-2 hover:border-border-strong hover:bg-panel-hover hover:text-ink',
          )"
        >
          {{ item.value }}
        </PaginationListItem>
        <PaginationEllipsis
          v-else
          class="inline-flex h-9 w-6 items-center justify-center text-[0.8125rem] text-ink-muted"
        >
          &hellip;
        </PaginationEllipsis>
      </template>

      <PaginationNext
        class="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-lg border border-border-subtle bg-panel-elevated/60 text-ink-2 transition-colors hover:border-border-strong hover:bg-panel-hover hover:text-ink disabled:cursor-not-allowed disabled:opacity-40"
      >
        <AppIcon icon="$chevronRight" :size="17" />
      </PaginationNext>
    </PaginationList>
  </PaginationRoot>
</template>
