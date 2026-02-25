<script setup lang="ts">
import { ref, computed, nextTick } from 'vue'
import type { TagInfo } from '../api/types'

const props = defineProps<{
  modelValue: string[]
  allTags: TagInfo[]
}>()

const emit = defineEmits<{
  'update:modelValue': [tags: string[]]
}>()

const input = ref('')
const showDropdown = ref(false)
const highlightIndex = ref(-1)
const inputEl = ref<HTMLInputElement | null>(null)

const suggestions = computed(() => {
  const q = input.value.toLowerCase().trim()
  if (!q) return []
  return props.allTags.filter(
    t => t.name.toLowerCase().includes(q) && !props.modelValue.includes(t.name)
  )
})

function addTag(name: string) {
  const trimmed = name.trim().replace(/,/g, '')
  if (!trimmed || props.modelValue.includes(trimmed)) return
  emit('update:modelValue', [...props.modelValue, trimmed])
  input.value = ''
  showDropdown.value = false
  highlightIndex.value = -1
}

function removeTag(index: number) {
  const next = [...props.modelValue]
  next.splice(index, 1)
  emit('update:modelValue', next)
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (suggestions.value.length > 0) {
      showDropdown.value = true
      highlightIndex.value = Math.min(
        highlightIndex.value + 1,
        suggestions.value.length - 1,
      )
    }
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    highlightIndex.value = Math.max(highlightIndex.value - 1, -1)
  } else if (e.key === 'Enter' || e.key === ',') {
    e.preventDefault()
    if (highlightIndex.value >= 0 && highlightIndex.value < suggestions.value.length) {
      addTag(suggestions.value[highlightIndex.value].name)
    } else if (input.value.trim()) {
      addTag(input.value)
    }
  } else if (e.key === 'Escape') {
    showDropdown.value = false
    highlightIndex.value = -1
  } else if (e.key === 'Backspace' && !input.value && props.modelValue.length) {
    removeTag(props.modelValue.length - 1)
  }
}

function handleInput() {
  showDropdown.value = input.value.trim().length > 0
  highlightIndex.value = -1
}

function handleBlur() {
  // Delay so click on suggestion registers before dropdown hides
  setTimeout(() => {
    if (input.value.trim()) {
      addTag(input.value)
    }
    showDropdown.value = false
    highlightIndex.value = -1
  }, 150)
}

function selectSuggestion(name: string) {
  addTag(name)
  nextTick(() => inputEl.value?.focus())
}

function focusInput() {
  inputEl.value?.focus()
}
</script>

<template>
  <div
    class="relative flex items-center flex-wrap gap-1.5 cursor-text"
    @click="focusInput"
  >
    <span
      v-for="(tag, i) in modelValue"
      :key="tag"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
    >
      {{ tag }}
      <button
        class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
        @click.stop="removeTag(i)"
      >&times;</button>
    </span>

    <div class="relative">
      <input
        ref="inputEl"
        v-model="input"
        type="text"
        placeholder="Add tag..."
        class="border-none outline-none bg-transparent text-sm text-gray-700 placeholder-gray-400 w-28 py-0.5"
        @input="handleInput"
        @keydown="handleKeydown"
        @blur="handleBlur"
      >

      <!-- Autocomplete dropdown -->
      <div
        v-if="showDropdown && suggestions.length > 0"
        class="absolute left-0 top-full mt-1 w-52 bg-white border border-gray-200 rounded-lg shadow-lg z-40 py-1 max-h-48 overflow-y-auto"
      >
        <div
          v-for="(tag, i) in suggestions"
          :key="tag.name"
          class="px-3 py-1.5 text-sm cursor-pointer flex items-center justify-between"
          :class="i === highlightIndex ? 'bg-indigo-50 text-indigo-700' : 'text-gray-700 hover:bg-gray-50'"
          @mousedown.prevent="selectSuggestion(tag.name)"
        >
          <span>{{ tag.name }}</span>
          <span class="text-xs text-gray-400">{{ tag.count }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
