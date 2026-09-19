<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { BLUR_COMMIT_DELAY } from '@/utils/timing'

const { t } = useI18n()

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
  /** Hide the search input — use for short option lists */
  searchable?: boolean
  /** Value(s) that always appear in the dropdown regardless of search query */
  pinned?: string | string[]
  /** Multi-select display: 'inline' = tag chips + input, 'dropdown' = trigger button with checkmarks */
  multiDisplay?: 'inline' | 'dropdown'
  ariaLabel?: string
  ariaDescribedby?: string
  ariaBusy?: 'true' | 'false'
  ariaInvalid?: 'true' | 'false'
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
  searchable: true,
  pinned: () => [],
  multiDisplay: 'inline',
})

const emit = defineEmits<{
  'update:modelValue': [value: string | string[]]
}>()

const open = ref(false)
const query = ref('')
const highlightIndex = ref(-1)
const rootEl = ref<HTMLElement | null>(null)
const searchEl = ref<HTMLInputElement | null>(null)

/** Whether to render multi-select as a dropdown trigger (vs inline tag-input) */
const isDropdownMulti = computed(() => props.multiple && props.multiDisplay === 'dropdown')

/** Whether to use the dropdown trigger template (single mode OR dropdown-multi) */
const useTrigger = computed(() => !props.multiple || isDropdownMulti.value)

// --- Trigger label ---

const selectedLabel = computed(() => {
  if (isDropdownMulti.value) {
    const selected = props.modelValue as string[]
    if (selected.length === 0) return ''
    if (selected.length <= 2) {
      return selected.map(v => {
        const opt = props.options.find(o => o[props.valueKey] === v)
        return opt ? opt[props.labelKey] : v
      }).join(', ')
    }
    return `${selected.length} selected`
  }
  if (props.multiple) return ''
  const opt = props.options.find(o => o[props.valueKey] === props.modelValue)
  return opt ? opt[props.labelKey] : ''
})

/** Icon to show in the trigger — selected option's icon (via iconKey) if available, else the icon prop */
const triggerIcon = computed(() => {
  if (!props.multiple && props.iconKey && props.modelValue) {
    const opt = props.options.find(o => o[props.valueKey] === props.modelValue)
    if (opt && opt[props.iconKey]) return String(opt[props.iconKey])
  }
  return props.icon
})

const hasValue = computed(() => {
  if (props.multiple) return (props.modelValue as string[]).length > 0
  return !!props.modelValue
})

const showClear = computed(() =>
  props.clearable && hasValue.value && !props.disabled
)

// --- Toggle / close ---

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

// --- Single select ---

function select(opt: Record<string, any>) {
  emit('update:modelValue', opt[props.valueKey] as string)
  close()
}

function clearSelection(e: Event) {
  e.stopPropagation()
  if (props.multiple) {
    emit('update:modelValue', [])
  } else {
    emit('update:modelValue', '')
  }
  close()
}

// --- Multi: dropdown toggle ---

function toggleMultiOption(opt: Record<string, any>) {
  const value = opt[props.valueKey] as string
  const selected = props.modelValue as string[]
  if (selected.includes(value)) {
    emit('update:modelValue', selected.filter(v => v !== value))
  } else {
    emit('update:modelValue', [...selected, value])
  }
  highlightIndex.value = -1
  // Keep dropdown open for multi-select
}

// --- Multi: inline tag-input ---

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
  if (!props.multiple || isDropdownMulti.value) return
  setTimeout(() => {
    if (props.creatable && query.value.trim()) {
      addTag(query.value)
    }
    open.value = false
    highlightIndex.value = -1
  }, BLUR_COMMIT_DELAY)
}

// --- Shared ---

function isSelected(opt: Record<string, any>): boolean {
  if (props.multiple) {
    return (props.modelValue as string[]).includes(opt[props.valueKey] as string)
  }
  return opt[props.valueKey] === props.modelValue
}

function selectOption(opt: Record<string, any>) {
  if (isDropdownMulti.value) {
    toggleMultiOption(opt)
  } else if (props.multiple) {
    addTag(opt[props.valueKey])
    nextTick(() => searchEl.value?.focus())
  } else {
    select(opt)
  }
}

const pinnedSet = computed(() => {
  if (!props.pinned) return new Set<string>()
  return new Set(Array.isArray(props.pinned) ? props.pinned : [props.pinned])
})

const filtered = computed(() => {
  const q = query.value.toLowerCase().trim()
  let result = props.options

  // Inline multi: hide already-selected from dropdown
  if (props.multiple && !isDropdownMulti.value) {
    const selected = props.modelValue as string[]
    result = result.filter(o => !selected.includes(o[props.valueKey] as string))
  }

  // Inline multi: show nothing until user types (TagInput behavior)
  if (!q) return (props.multiple && !isDropdownMulti.value) ? [] : result

  const pins = pinnedSet.value
  return result.filter(o =>
    pins.has(String(o[props.valueKey])) || String(o[props.labelKey]).toLowerCase().includes(q)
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
      selectOption(filtered.value[highlightIndex.value]!)
    } else if (props.multiple && !isDropdownMulti.value && props.creatable && query.value.trim()) {
      addTag(query.value)
    }
  } else if (e.key === ',' && props.multiple && !isDropdownMulti.value) {
    e.preventDefault()
    if (highlightIndex.value >= 0 && highlightIndex.value < filtered.value.length) {
      selectOption(filtered.value[highlightIndex.value]!)
    } else if (props.creatable && query.value.trim()) {
      addTag(query.value)
    }
  } else if (e.key === 'Escape') {
    close()
  } else if (e.key === 'Backspace' && props.multiple && !isDropdownMulti.value && !query.value) {
    const selected = props.modelValue as string[]
    if (selected.length) removeTag(selected.length - 1)
  }
}

function handleInput() {
  highlightIndex.value = -1
  if (props.multiple && !isDropdownMulti.value) {
    open.value = query.value.trim().length > 0
  }
}

function handleClickOutside(e: MouseEvent) {
  if (rootEl.value && !rootEl.value.contains(e.target as Node)) {
    if (props.multiple && !isDropdownMulti.value && props.creatable && query.value.trim()) {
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
      clear: 'w-4 h-4 text-xs',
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
      clear: 'w-5 h-5 text-sm',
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
      clear: 'w-4.5 h-4.5 text-xs',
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

    <!-- === TRIGGER MODE (single + dropdown-multi) === -->
    <template v-if="useTrigger">
      <!-- Trigger -->
      <button
        type="button"
        class="select-trigger"
        :class="[
          sz.trigger,
          open ? 'ring-admin-accent' : '',
        ]"
        :disabled="disabled"
        :aria-label="ariaLabel"
        :aria-describedby="ariaDescribedby"
        :aria-busy="ariaBusy"
        :aria-invalid="ariaInvalid"
        @click="toggle"
      >
        <div v-if="triggerIcon" :class="[triggerIcon, sz.icon, hasValue ? 'text-admin-accent' : 'text-admin-muted']" class="shrink-0" />
        <span :class="hasValue ? 'text-admin-fg' : 'text-admin-muted'">
          {{ selectedLabel || placeholder }}
        </span>
        <span
          v-if="showClear"
          role="button"
          tabindex="-1"
          class="shrink-0 inline-flex items-center justify-center rounded-full text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft transition-colors"
          :class="sz.clear"
          :title="t('ui.searchSelect.clear')"
          @click="clearSelection"
          @mousedown.prevent
        >&times;</span>
        <div
          class="i-carbon-chevron-down text-admin-muted shrink-0 transition-transform duration-150"
          :class="[sz.chevron, open ? 'rotate-180' : '']"
        />
      </button>

      <!-- Dropdown -->
      <Transition name="ss-dropdown">
        <div
          v-if="open"
          class="absolute left-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-lg z-50 flex flex-col overflow-hidden"
          :class="[secondaryKey ? 'w-75' : 'w-56', sz.dropdown]"
          style="box-shadow: 0 4px 16px rgba(0,0,0,0.08), 0 1px 3px rgba(0,0,0,0.04);"
        >
          <!-- Search input -->
          <div v-if="searchable" class="p-1 border-b border-admin-border">
            <div class="relative">
              <div class="i-carbon-search absolute top-1/2 -translate-y-1/2 text-admin-muted pointer-events-none" :class="sz.searchIcon" />
              <input
                ref="searchEl"
                v-model="query"
                type="text"
                :placeholder="t('ui.searchSelect.searchPlaceholder')"
                class="w-full rounded-md border-none ring-1 ring-admin-border bg-admin-accent-soft outline-none placeholder-admin-muted transition-colors focus:ring-admin-accent focus:bg-admin-surface"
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
              :key="String(opt[valueKey])"
              class="rounded-md cursor-pointer transition-colors"
              :class="[
                secondaryKey ? sz.optionSecondaryPad : sz.optionPad,
                i === highlightIndex
                  ? 'bg-admin-accent-soft text-admin-accent'
                  : isSelected(opt)
                    ? 'bg-admin-accent-soft text-admin-fg'
                    : 'text-admin-fg hover:bg-admin-accent-soft',
                isSelected(opt) ? 'font-medium' : '',
              ]"
              @mousedown.prevent="selectOption(opt)"
            >
              <div class="flex items-center justify-between">
                <span class="flex items-center gap-1.5">
                  <div v-if="iconKey && opt[iconKey]" :class="String(opt[iconKey])" class="text-admin-muted shrink-0" />
                  {{ opt[labelKey] }}
                </span>
                <div v-if="isSelected(opt)" class="i-carbon-checkmark text-[10px] text-admin-accent" />
              </div>
              <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-admin-muted mt-0.5" :class="iconKey && opt[iconKey] ? 'ml-5.5' : ''">{{ opt[secondaryKey] }}</div>
            </div>
            <div v-if="!filtered.length" class="px-3 py-2 text-admin-muted text-center">
              {{ t('ui.searchSelect.noResults') }}
            </div>
          </div>
        </div>
      </Transition>
    </template>

    <!-- === INLINE MULTI MODE (tag chips + input) === -->
    <template v-else>
      <div
        class="flex items-center flex-wrap gap-1.5 cursor-text"
        @click="searchEl?.focus()"
      >
        <span
          v-for="(tag, i) in (modelValue as string[])"
          :key="tag"
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-admin-accent-soft text-admin-accent font-medium"
          data-testid="tag-chip"
        >
          {{ tag }}
          <button
            class="text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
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
            :aria-label="ariaLabel"
            :aria-describedby="ariaDescribedby"
            :aria-busy="ariaBusy"
            :aria-invalid="ariaInvalid"
            class="border-none outline-none bg-transparent text-sm text-admin-fg placeholder-admin-muted w-28 py-0.5"
            @input="handleInput"
            @keydown="handleKeydown"
            @blur="handleBlur"
          >

          <!-- Autocomplete dropdown -->
          <Transition name="ss-dropdown">
            <div
              v-if="open && filtered.length > 0"
              class="absolute left-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-lg z-40 p-1 max-h-48 overflow-y-auto"
              :class="[secondaryKey ? 'w-75' : 'w-56', sz.dropdown]"
              style="box-shadow: 0 4px 16px rgba(0,0,0,0.08), 0 1px 3px rgba(0,0,0,0.04);"
            >
              <div
                v-for="(opt, i) in filtered"
                :key="String(opt[valueKey])"
                class="rounded-md cursor-pointer transition-colors"
                :class="[
                  secondaryKey ? sz.optionSecondaryPad : sz.optionPad,
                  i === highlightIndex ? 'bg-admin-accent-soft text-admin-accent' : 'text-admin-fg hover:bg-admin-accent-soft',
                ]"
                @mousedown.prevent="selectOption(opt)"
              >
                <div class="flex items-center justify-between">
                  <span class="flex items-center gap-1.5">
                    <div v-if="iconKey && opt[iconKey]" :class="String(opt[iconKey])" class="text-admin-muted shrink-0" />
                    {{ opt[labelKey] }}
                  </span>
                </div>
                <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-admin-muted mt-0.5" :class="iconKey && opt[iconKey] ? 'ml-5.5' : ''">{{ opt[secondaryKey] }}</div>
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
