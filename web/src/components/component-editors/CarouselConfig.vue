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
  <!-- Layout -->
  <template v-if="activeGroup === 'layout'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Max height</label>
      <input
        type="range"
        min="200" max="1000" step="50"
        :value="config.max_height ?? '500'"
        class="flex-1 accent-indigo-500"
        @input="emit('update', 'max_height', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-gray-500 w-12 text-right tabular-nums">
        {{ config.max_height ?? '500' }}px
      </span>
    </div>
  </template>

  <!-- Controls -->
  <template v-if="activeGroup === 'controls'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Show arrows</label>
      <input
        type="checkbox"
        class="shrink-0 cursor-pointer accent-indigo-500"
        :checked="(config.show_arrows ?? 'true') === 'true'"
        @change="emit('update', 'show_arrows', ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
      />
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Show dots</label>
      <input
        type="checkbox"
        class="shrink-0 cursor-pointer accent-indigo-500"
        :checked="(config.show_dots ?? 'true') === 'true'"
        @change="emit('update', 'show_dots', ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
      />
    </div>
  </template>

  <!-- Animation -->
  <template v-if="activeGroup === 'animation'">
    <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
      <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Transition speed</label>
      <input
        type="range"
        min="100" max="1000" step="50"
        :value="config.transition_speed ?? '300'"
        class="flex-1 accent-indigo-500"
        @input="emit('update', 'transition_speed', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-gray-500 w-14 text-right tabular-nums">
        {{ config.transition_speed ?? '300' }}ms
      </span>
    </div>
  </template>
</template>
