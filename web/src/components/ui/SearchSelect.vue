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
  iconKey?: string
  size?: 'sm' | 'md' | 'lg'
  icon?: string
  clearable?: boolean
}>(), {
  labelKey: 'name',
  valueKey: 'slug',
  placeholder: 'Select...',
  disabled: false,
  multiple: false,
  creatable: false,
  secondaryKey: '',
  iconKey: '',
  size: 'md',
  icon: '',
  clearable: true,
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

const showClear = computed(() =>
  props.clearable && !props.multiple && !!props.modelValue && !props.disabled
)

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

function clearSelection(e: Event) {
  e.stopPropagation()
  emit('update:modelValue', '')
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

// --- Size config ---

const sz = computed(() => {
  switch (props.size) {
    case 'sm': return {
      trigger: 'text-[11px] px-1.5 py-0.5 gap-1 h-6.5',
      icon: 'text-[11px]',
      chevron: 'text-[9px]',
      clear: 'w-3.5 h-3.5 text-[9px]',
      dropdown: 'text-[11px]',
      searchPad: 'py-0.5 pl-6 pr-2',
      searchIcon: 'left-2 text-[11px]',
      optionPad: 'px-2.5 py-1',
      optionSecondaryPad: 'px-2.5 py-1.5',
    }
    case 'lg': return {
      trigger: 'text-sm px-2.5 py-1.5 gap-1.5 h-9',
      icon: 'text-sm',
      chevron: 'text-[11px]',
      clear: 'w-4.5 h-4.5 text-xs',
      dropdown: 'text-sm',
      searchPad: 'py-1.5 pl-8 pr-2.5',
      searchIcon: 'left-2.5 text-sm',
      optionPad: 'px-3 py-2',
      optionSecondaryPad: 'px-3 py-2.5',
    }
    default: return {
      trigger: 'text-xs px-2 py-1 gap-1 h-7.5',
      icon: 'text-xs',
      chevron: 'text-[10px]',
      clear: 'w-4 h-4 text-[10px]',
      dropdown: 'text-xs',
      searchPad: 'py-1 pl-7 pr-2',
      searchIcon: 'left-2 text-xs',
      optionPad: 'px-2.5 py-1.5',
      optionSecondaryPad: 'px-2.5 py-2',
    }
  }
})
</script>

<template>
  <div ref="rootEl" class="relative inline-flex">

    <!-- === SINGLE MODE === -->
    <template v-if="!multiple">
      <!-- Trigger -->
      <button
        type="button"
        class="appearance-none rounded-md border border-gray-300 bg-white outline-none cursor-pointer flex items-center hover:border-indigo-300 hover:bg-indigo-50/30 transition-all disabled:opacity-50 disabled:cursor-not-allowed"
        :class="[
          sz.trigger,
          open ? 'border-indigo-400 ring-2 ring-indigo-500/10' : '',
        ]"
        :disabled="disabled"
        @click="toggle"
      >
        <div v-if="icon" :class="[icon, sz.icon]" class="text-gray-400 shrink-0" />
        <span :class="modelValue ? 'text-gray-700' : 'text-gray-400'">
          {{ selectedLabel || placeholder }}
        </span>
        <span
          v-if="showClear"
          role="button"
          tabindex="-1"
          class="shrink-0 inline-flex items-center justify-center rounded-full text-gray-300 hover:text-gray-500 hover:bg-gray-100 transition-colors"
          :class="sz.clear"
          title="Clear"
          @click="clearSelection"
          @mousedown.prevent
        >&times;</span>
        <div
          class="i-carbon-chevron-down text-gray-400 shrink-0 transition-transform duration-150"
          :class="[sz.chevron, open ? 'rotate-180' : '']"
        />
      </button>

      <!-- Dropdown -->
      <Transition name="ss-dropdown">
        <div
          v-if="open"
          class="absolute left-0 top-full mt-1 bg-white border border-gray-200 rounded-lg z-50 flex flex-col overflow-hidden"
          :class="[secondaryKey ? 'w-75' : 'w-56', sz.dropdown]"
          style="box-shadow: 0 4px 16px rgba(0,0,0,0.08), 0 1px 3px rgba(0,0,0,0.04);"
        >
          <!-- Search input -->
          <div class="p-1 border-b border-gray-100">
            <div class="relative">
              <div class="i-carbon-search absolute top-1/2 -translate-y-1/2 text-gray-400 pointer-events-none" :class="sz.searchIcon" />
              <input
                ref="searchEl"
                v-model="query"
                type="text"
                placeholder="Search..."
                class="w-full rounded-md border border-gray-200 bg-gray-50/80 outline-none placeholder-gray-400 transition-colors focus:border-indigo-300 focus:bg-white"
                :class="sz.searchPad"
                @input="handleInput"
                @keydown="handleKeydown"
              >
            </div>
          </div>

          <!-- Options -->
          <div class="max-h-48 overflow-y-auto p-1">
            <div
              v-for="(opt, i) in filtered"
              :key="opt[valueKey]"
              class="rounded-md cursor-pointer transition-colors"
              :class="[
                secondaryKey ? sz.optionSecondaryPad : sz.optionPad,
                i === highlightIndex
                  ? 'bg-indigo-50 text-indigo-700'
                  : opt[valueKey] === modelValue
                    ? 'bg-gray-50 text-gray-900'
                    : 'text-gray-700 hover:bg-gray-50',
                opt[valueKey] === modelValue ? 'font-medium' : '',
              ]"
              @mousedown.prevent="selectOption(opt)"
            >
              <div class="flex items-center justify-between">
                <span class="flex items-center gap-1.5">
                  <div v-if="iconKey && opt[iconKey]" :class="String(opt[iconKey])" class="text-gray-400 shrink-0" />
                  {{ opt[labelKey] }}
                </span>
                <div v-if="opt[valueKey] === modelValue" class="i-carbon-checkmark text-[10px] text-indigo-500" />
              </div>
              <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-gray-400 mt-0.5" :class="iconKey && opt[iconKey] ? 'ml-5.5' : ''">{{ opt[secondaryKey] }}</div>
            </div>
            <div v-if="!filtered.length" class="px-3 py-2 text-gray-400 text-center">
              No results
            </div>
          </div>
        </div>
      </Transition>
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
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700 font-medium"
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
          <Transition name="ss-dropdown">
            <div
              v-if="open && filtered.length > 0"
              class="absolute left-0 top-full mt-1 bg-white border border-gray-200 rounded-lg z-40 p-1 max-h-48 overflow-y-auto"
              :class="[secondaryKey ? 'w-75' : 'w-56', sz.dropdown]"
              style="box-shadow: 0 4px 16px rgba(0,0,0,0.08), 0 1px 3px rgba(0,0,0,0.04);"
            >
              <div
                v-for="(opt, i) in filtered"
                :key="opt[valueKey]"
                class="rounded-md cursor-pointer transition-colors"
                :class="[
                  secondaryKey ? sz.optionSecondaryPad : sz.optionPad,
                  i === highlightIndex ? 'bg-indigo-50 text-indigo-700' : 'text-gray-700 hover:bg-gray-50',
                ]"
                @mousedown.prevent="selectOption(opt)"
              >
                <div class="flex items-center justify-between">
                  <span class="flex items-center gap-1.5">
                    <div v-if="iconKey && opt[iconKey]" :class="String(opt[iconKey])" class="text-gray-400 shrink-0" />
                    {{ opt[labelKey] }}
                  </span>
                </div>
                <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-gray-400 mt-0.5" :class="iconKey && opt[iconKey] ? 'ml-5.5' : ''">{{ opt[secondaryKey] }}</div>
              </div>
            </div>
          </Transition>
        </div>
      </div>
    </template>

  </div>
</template>

<style scoped>
.ss-dropdown-enter-active { transition: opacity 0.15s ease-out, transform 0.15s ease-out; }
.ss-dropdown-leave-active { transition: opacity 0.1s ease-in, transform 0.1s ease-in; }
.ss-dropdown-enter-from { opacity: 0; transform: translateY(-4px); }
.ss-dropdown-leave-to { opacity: 0; transform: translateY(-2px); }
</style>
