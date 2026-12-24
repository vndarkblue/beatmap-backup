<template>
  <form class="view-form flex flex-col gap-5" v-bind="$attrs" @submit.prevent>
    <slot />
  </form>
</template>

<script setup lang="ts">
defineOptions({
  inheritAttrs: false,
});
</script>
