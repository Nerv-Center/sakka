<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onUnmounted } from 'vue'

const props = withDefaults(defineProps<{
  modelValue: string
  options: Record<string, any>[]
  labelKey?: string
  valueKey?: string
  placeholder?: string
  disabled?: boolean
}>(), {
  labelKey: 'name',
  valueKey: 'slug',
  placeholder: 'Select...',
  disabled: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const open = ref(false)
const query = ref('')
const highlightIndex = ref(-1)
const rootEl = ref<HTMLElement | null>(null)
const searchEl = ref<HTMLInputElement | null>(null)

const selectedLabel = computed(() => {
  const opt = props.options.find(o => o[props.valueKey] === props.modelValue)
  return opt ? opt[props.labelKey] : ''
})

const filtered = computed(() => {
  const q = query.value.toLowerCase().trim()
  if (!q) return props.options
  return props.options.filter(o =>
    String(o[props.labelKey]).toLowerCase().includes(q)
  )
})

function toggle() {
  if (props.disabled) return
  if (open.value) {
    close()
  } else {
    open.value = true
    query.value = ''
    highlightIndex.value = -1
    nextTick(() => searchEl.value?.focus())
  }
}

function close() {
  open.value = false
  query.value = ''
  highlightIndex.value = -1
}

function select(opt: Record<string, any>) {
  emit('update:modelValue', opt[props.valueKey])
  close()
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    highlightIndex.value = Math.min(
      highlightIndex.value + 1,
      filtered.value.length - 1,
    )
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    highlightIndex.value = Math.max(highlightIndex.value - 1, -1)
  } else if (e.key === 'Enter') {
    e.preventDefault()
    if (highlightIndex.value >= 0 && highlightIndex.value < filtered.value.length) {
      select(filtered.value[highlightIndex.value])
    }
  } else if (e.key === 'Escape') {
    close()
  }
}

function handleInput() {
  highlightIndex.value = -1
}

function handleClickOutside(e: MouseEvent) {
  if (open.value && rootEl.value && !rootEl.value.contains(e.target as Node)) {
    close()
  }
}

onMounted(() => document.addEventListener('mousedown', handleClickOutside))
onUnmounted(() => document.removeEventListener('mousedown', handleClickOutside))
</script>

<template>
  <div ref="rootEl" class="relative inline-flex">
    <!-- Trigger -->
    <button
      type="button"
      class="appearance-none px-2.5 py-1 text-xs rounded-md border border-gray-200 bg-white outline-none cursor-pointer flex items-center gap-1 hover:border-gray-300 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
      :class="open ? 'border-indigo-400' : ''"
      :disabled="disabled"
      @click="toggle"
    >
      <span :class="modelValue ? 'text-gray-700' : 'text-gray-400'">
        {{ selectedLabel || placeholder }}
      </span>
      <div class="i-carbon-chevron-down text-[10px] text-gray-400 ml-0.5"></div>
    </button>

    <!-- Dropdown -->
    <div
      v-if="open"
      class="absolute left-0 top-full mt-1 w-52 bg-white border border-gray-200 rounded-lg shadow-lg z-50 flex flex-col overflow-hidden"
    >
      <!-- Search input -->
      <div class="p-1.5 border-b border-gray-100">
        <input
          ref="searchEl"
          v-model="query"
          type="text"
          placeholder="Search..."
          class="w-full px-2 py-1 text-xs rounded border border-gray-200 bg-white outline-none focus:border-indigo-400 placeholder-gray-400"
          @input="handleInput"
          @keydown="handleKeydown"
        >
      </div>

      <!-- Options -->
      <div class="max-h-48 overflow-y-auto py-1">
        <div
          v-for="(opt, i) in filtered"
          :key="opt[valueKey]"
          class="px-3 py-1.5 text-xs cursor-pointer flex items-center justify-between"
          :class="[
            i === highlightIndex ? 'bg-indigo-50 text-indigo-700' : 'text-gray-700 hover:bg-gray-50',
            opt[valueKey] === modelValue ? 'font-medium' : '',
          ]"
          @mousedown.prevent="select(opt)"
        >
          <span>{{ opt[labelKey] }}</span>
          <div v-if="opt[valueKey] === modelValue" class="i-carbon-checkmark text-[10px] text-indigo-500"></div>
        </div>
        <div v-if="!filtered.length" class="px-3 py-2 text-xs text-gray-400 text-center">
          No results
        </div>
      </div>
    </div>
  </div>
</template>
