<template>
  <UiTooltip :text="badgeInfo.tooltip" side="top">
    <UiBadge :variant="badgeInfo.variant" size="xs" class="cursor-default">
      {{ badgeInfo.label }}
    </UiBadge>
  </UiTooltip>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { UiBadge, UiTooltip } from '@/components/ui';
import type { UiBadgeVariant } from '@/components/ui/UiBadge.vue';
import type { SkinClassification } from '@/bindings/tauri';

const props = defineProps<{
  classification: SkinClassification;
}>();

const { t } = useI18n();

interface BadgeConfig {
  variant: UiBadgeVariant;
  label: string;
  tooltip: string;
}

const badgeInfo = computed<BadgeConfig>(() => {
  switch (props.classification) {
    case 'universal':
      return {
        variant: 'green',
        label: t('skins.classification.universal'),
        tooltip: t('skins.classification.universalTooltip'),
      };
    case 'partial_stable':
      return {
        variant: 'cyan',
        label: t('skins.classification.partial_stable'),
        tooltip: t('skins.classification.partialStableTooltip'),
      };
    case 'lazer_only':
      return {
        variant: 'warning',
        label: t('skins.classification.lazer_only'),
        tooltip: t('skins.classification.lazerOnlyTooltip'),
      };
    default:
      return {
        variant: 'neutral',
        label: String(props.classification),
        tooltip: '',
      };
  }
});
</script>
