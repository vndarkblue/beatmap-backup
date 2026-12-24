<template>
  <div
    class="mx-auto flex min-h-full w-full flex-col px-7 pt-5 pb-8"
    :class="wide ? 'max-w-[104rem]' : 'max-w-[74rem]'"
  >
    <header class="mb-5 flex flex-wrap items-center justify-between gap-3 select-none">
      <h1 class="text-2xl font-bold tracking-[-0.015em] text-ink" :lang="lang">
        {{ title }}
      </h1>
      <slot name="header-actions" />
    </header>
    <slot />
  </div>
</template>

<script setup lang="ts">
defineProps<{
  title: string;
  lang?: string;
  wide?: boolean;
}>();
</script>
