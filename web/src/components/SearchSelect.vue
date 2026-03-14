<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onUnmounted } from 'vue'
import { BLUR_COMMIT_DELAY } from '@/utils/timing'

type OptionRecord = Record<string, string | number | boolean | null | undefined>

const props = withDefaults(defineProps<{
  modelValue: string | string[]
  options: OptionRecord[]
  labelKey?: string
  valueKey?: string
  placeholder?: string
  disabled?: boolean
  multiple?: boolean
  creatable?: boolean
  secondaryKey?: string
}>(), {
  labelKey: 'name',
  valueKey: 'slug',
  placeholder: 'Select...',
  disabled: false,
  multiple: false,
  creatable: false,
  secondaryKey: '',
})

const emit = defineEmits<{
  'update:modelValue': [value: string | string[]]
}>()

const open = ref(false)
const query = ref('')
const highlightIndex = ref(-1)
const rootEl = ref<HTMLElement | null>(null)
const searchEl = ref<HTMLInputElement | null>(null)

// --- Single mode ---

const selectedLabel = computed(() => {
  if (props.multiple) return ''
  const opt = props.options.find(o => o[props.valueKey] === props.modelValue)
  return opt ? opt[props.labelKey] : ''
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

function select(opt: Record<string, any>) {
  emit('update:modelValue', opt[props.valueKey] as string)
  close()
}

// --- Multi mode ---

function addTag(value: string) {
  const trimmed = value.trim().replace(/,/g, '')
  if (!trimmed) return
  const selected = props.modelValue as string[]
  if (selected.includes(trimmed)) return
  emit('update:modelValue', [...selected, trimmed])
  query.value = ''
  open.value = false
  highlightIndex.value = -1
}

function removeTag(index: number) {
  const selected = [...(props.modelValue as string[])]
  selected.splice(index, 1)
  emit('update:modelValue', selected)
}

function handleBlur() {
  if (!props.multiple) return
  setTimeout(() => {
    if (props.creatable && query.value.trim()) {
      addTag(query.value)
    }
    open.value = false
    highlightIndex.value = -1
  }, BLUR_COMMIT_DELAY)
}

// --- Shared ---

function close() {
  open.value = false
  query.value = ''
  highlightIndex.value = -1
}

function selectOption(opt: Record<string, any>) {
  if (props.multiple) {
    addTag(opt[props.valueKey])
    nextTick(() => searchEl.value?.focus())
  } else {
    select(opt)
  }
}

const filtered = computed(() => {
  const q = query.value.toLowerCase().trim()
  let result = props.options

  if (props.multiple) {
    const selected = props.modelValue as string[]
    result = result.filter(o => !selected.includes(o[props.valueKey]))
  }

  // Multi mode: show nothing until user types (TagInput behavior)
  if (!q) return props.multiple ? [] : result

  return result.filter(o =>
    String(o[props.labelKey]).toLowerCase().includes(q)
  )
})

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (filtered.value.length > 0) {
      open.value = true
      highlightIndex.value = Math.min(
        highlightIndex.value + 1,
        filtered.value.length - 1,
      )
    }
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    highlightIndex.value = Math.max(highlightIndex.value - 1, -1)
  } else if (e.key === 'Enter') {
    e.preventDefault()
    if (highlightIndex.value >= 0 && highlightIndex.value < filtered.value.length) {
      selectOption(filtered.value[highlightIndex.value])
    } else if (props.multiple && props.creatable && query.value.trim()) {
      addTag(query.value)
    }
  } else if (e.key === ',' && props.multiple) {
    e.preventDefault()
    if (highlightIndex.value >= 0 && highlightIndex.value < filtered.value.length) {
      selectOption(filtered.value[highlightIndex.value])
    } else if (props.creatable && query.value.trim()) {
      addTag(query.value)
    }
  } else if (e.key === 'Escape') {
    close()
  } else if (e.key === 'Backspace' && props.multiple && !query.value) {
    const selected = props.modelValue as string[]
    if (selected.length) removeTag(selected.length - 1)
  }
}

function handleInput() {
  highlightIndex.value = -1
  if (props.multiple) {
    open.value = query.value.trim().length > 0
  }
}

function handleClickOutside(e: MouseEvent) {
  if (rootEl.value && !rootEl.value.contains(e.target as Node)) {
    if (props.multiple && props.creatable && query.value.trim()) {
      addTag(query.value)
    }
    if (open.value) close()
  }
}

onMounted(() => document.addEventListener('mousedown', handleClickOutside))
onUnmounted(() => document.removeEventListener('mousedown', handleClickOutside))
</script>

<template>
  <div ref="rootEl" class="relative inline-flex">

    <!-- === SINGLE MODE === -->
    <template v-if="!multiple">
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
        class="absolute left-0 top-full mt-1 bg-white border border-gray-200 rounded-lg shadow-lg z-50 flex flex-col overflow-hidden"
        :class="secondaryKey ? 'w-72' : 'w-52'"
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
            class="px-3 cursor-pointer"
            :class="[
              secondaryKey ? 'py-2' : 'py-1.5',
              i === highlightIndex ? 'bg-indigo-50 text-indigo-700' : 'text-gray-700 hover:bg-gray-50',
              opt[valueKey] === modelValue ? 'font-medium' : '',
            ]"
            @mousedown.prevent="selectOption(opt)"
          >
            <div class="flex items-center justify-between text-xs">
              <span>{{ opt[labelKey] }}</span>
              <div v-if="!secondaryKey && opt[valueKey] === modelValue" class="i-carbon-checkmark text-[10px] text-indigo-500"></div>
            </div>
            <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-gray-400 mt-0.5">{{ opt[secondaryKey] }}</div>
          </div>
          <div v-if="!filtered.length" class="px-3 py-2 text-xs text-gray-400 text-center">
            No results
          </div>
        </div>
      </div>
    </template>

    <!-- === MULTI MODE === -->
    <template v-else>
      <div
        class="flex items-center flex-wrap gap-1.5 cursor-text"
        @click="searchEl?.focus()"
      >
        <span
          v-for="(tag, i) in (modelValue as string[])"
          :key="tag"
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
          data-testid="tag-chip"
        >
          {{ tag }}
          <button
            class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
            @click.stop="removeTag(i)"
          >&times;</button>
        </span>

        <div class="relative">
          <input
            ref="searchEl"
            v-model="query"
            type="text"
            name="search"
            :placeholder="placeholder"
            class="border-none outline-none bg-transparent text-sm text-gray-700 placeholder-gray-400 w-28 py-0.5"
            @input="handleInput"
            @keydown="handleKeydown"
            @blur="handleBlur"
          >

          <!-- Autocomplete dropdown -->
          <div
            v-if="open && filtered.length > 0"
            class="absolute left-0 top-full mt-1 bg-white border border-gray-200 rounded-lg shadow-lg z-40 py-1 max-h-48 overflow-y-auto"
            :class="secondaryKey ? 'w-72' : 'w-52'"
          >
            <div
              v-for="(opt, i) in filtered"
              :key="opt[valueKey]"
              class="px-3 cursor-pointer"
              :class="[
                secondaryKey ? 'py-2' : 'py-1.5 text-sm',
                i === highlightIndex ? 'bg-indigo-50 text-indigo-700' : 'text-gray-700 hover:bg-gray-50',
              ]"
              @mousedown.prevent="selectOption(opt)"
            >
              <div class="flex items-center justify-between text-xs">
                <span>{{ opt[labelKey] }}</span>
              </div>
              <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-gray-400 mt-0.5">{{ opt[secondaryKey] }}</div>
            </div>
          </div>
        </div>
      </div>
    </template>

  </div>
</template>
