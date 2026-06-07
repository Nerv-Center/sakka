<script setup lang="ts">
defineProps<{
  config: Record<string, string>
  activeGroup: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()
</script>

<template>
  <!-- Style -->
  <template v-if="activeGroup === 'style'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Handle color</label>
      <div
        class="w-6 h-6 rounded border border-gray-300 shrink-0"
        :style="{ background: config.handle_color ?? '#ffffff' }"
      ></div>
      <span class="text-[10px] text-gray-400">Edit in Style &rsaquo; Colors</span>
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Handle width</label>
      <input
        type="range"
        min="1" max="6" step="1"
        :value="config.handle_width ?? '3'"
        class="flex-1 accent-admin-accent"
        @input="emit('update', 'handle_width', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
        {{ config.handle_width ?? '3' }}px
      </span>
    </div>
  </template>

  <!-- Labels -->
  <template v-if="activeGroup === 'labels'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Show labels</label>
      <input
        type="checkbox"
        class="shrink-0 cursor-pointer accent-admin-accent"
        :checked="(config.show_labels ?? 'true') === 'true'"
        @change="emit('update', 'show_labels', ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
      />
    </div>
  </template>
</template>
