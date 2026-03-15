<script setup lang="ts">
const props = withDefaults(defineProps<{
  title: string
  subtitle?: string
  open?: boolean
}>(), {
  open: false,
})

const emit = defineEmits<{
  'update:open': [value: boolean]
}>()

function toggle() {
  emit('update:open', !props.open)
}
</script>

<template>
  <div class="bg-white border border-gray-200 rounded-lg overflow-hidden">
    <button
      class="w-full px-4 py-3 flex items-center gap-2.5 text-sm text-left bg-transparent border-none cursor-pointer transition-colors hover:bg-gray-50"
      @click="toggle"
    >
      <div
        class="i-carbon-chevron-right text-xs text-gray-400 transition-transform shrink-0"
        :class="open ? 'rotate-90' : ''"
      />
      <span class="font-medium text-gray-700">{{ title }}</span>
      <span v-if="subtitle" class="ml-auto text-xs text-gray-400">{{ subtitle }}</span>
    </button>
    <div v-if="open" class="border-t border-gray-100 px-4 py-4">
      <slot />
    </div>
  </div>
</template>
