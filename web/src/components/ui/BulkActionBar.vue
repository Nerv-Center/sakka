<script setup lang="ts">
defineProps<{ count: number }>()
const emit = defineEmits<{ clear: [] }>()
</script>

<template>
  <div class="flex items-center gap-3 mb-3 px-3 py-2 bg-indigo-50 rounded-md border border-indigo-200">
    <span class="text-sm text-indigo-700 font-medium">{{ count }} selected</span>
    <slot />
    <button
      class="px-2.5 py-1 text-xs rounded-md border border-indigo-300 text-indigo-600 bg-white hover:bg-indigo-50 cursor-pointer transition-colors"
      @click="emit('clear')"
    >
      Clear selection
    </button>
  </div>
</template>
