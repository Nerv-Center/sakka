<script setup lang="ts">
/** The tooltip box for `useButtonTooltip`, drawn above the page so no container clips it. */
defineProps<{ id: string; visible: boolean; position: { left: string; top: string } }>()
const emit = defineEmits<{ pointerenter: []; pointerleave: [] }>()
</script>

<template>
  <Teleport to="body">
    <div
      v-if="visible"
      :id="id"
      role="tooltip"
      class="button-tooltip"
      :style="position"
      @pointerenter="emit('pointerenter')"
      @pointerleave="emit('pointerleave')"
    ><slot /></div>
  </Teleport>
</template>

<style scoped>
.button-tooltip {
  position: fixed;
  z-index: 100;
  width: max-content;
  max-width: min(280px, calc(100vw - 16px));
  box-sizing: border-box;
  padding: 6px 8px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  background: var(--admin-surface);
  color: var(--admin-fg);
  font: 12px/1.5 var(--font-ui, system-ui, sans-serif);
  overflow-wrap: anywhere;
}
</style>
