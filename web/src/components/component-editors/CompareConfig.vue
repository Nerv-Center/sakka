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
      <input
        type="color"
        :value="config.handle_color ?? '#ffffff'"
        class="w-8 h-8 border border-gray-200 rounded cursor-pointer"
        @input="emit('update', 'handle_color', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-gray-500 font-mono">
        {{ config.handle_color ?? '#ffffff' }}
      </span>
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Handle width</label>
      <input
        type="range"
        min="1" max="6" step="1"
        :value="config.handle_width ?? '3'"
        class="flex-1 accent-indigo-500"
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
        class="shrink-0 cursor-pointer accent-indigo-500"
        :checked="(config.show_labels ?? 'true') === 'true'"
        @change="emit('update', 'show_labels', ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
      />
    </div>
  </template>
</template>
