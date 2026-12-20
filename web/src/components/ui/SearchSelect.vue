<script setup lang="ts">
import { ref, computed, nextTick, watch, onMounted, onUnmounted, useId } from 'vue'
import { useListboxNavigation } from '@/composables/useListboxNavigation'
import { useI18n } from 'vue-i18n'
import EmptyState from '@/components/ui/EmptyState.vue'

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
  /** Options whose value under this key is truthy show as unavailable and cannot be picked. */
  disabledKey?: string
  size?: 'sm' | 'md' | 'lg'
  /** Form fields: size the trigger and menu to the containing field. */
  fullWidth?: boolean
  icon?: string
  clearable?: boolean
  /** Hide the search input — use for short option lists */
  searchable?: boolean
  /** Value(s) that always appear in the dropdown regardless of search query */
  pinned?: string | string[]
  /** The parent supplies matching options: typing does not filter them here, it emits `search`. */
  remote?: boolean
  /** Remote mode: a search is pending, so the menu shows a loading row, not "No results". */
  loading?: boolean
  /** Inline multi: an entry is added only by Enter. Leaving the field, clicking outside, comma and Backspace in an empty field do nothing. */
  enterOnly?: boolean
  /** Inline multi: the accessible name of a chip's remove button. */
  chipRemoveLabel?: (value: string) => string
  /** Multi-select display: 'inline' = tag chips + input, 'dropdown' = trigger button with checkmarks */
  multiDisplay?: 'inline' | 'dropdown'
  ariaLabel?: string
  /** Id of the visible label. The trigger is then named by that label followed by its chosen value, and `ariaLabel` is not used. */
  ariaLabelledby?: string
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
  disabledKey: '',
  size: 'md',
  fullWidth: false,
  icon: '',
  clearable: true,
  searchable: true,
  pinned: () => [],
  multiDisplay: 'inline',
})

const emit = defineEmits<{
  'update:modelValue': [value: string | string[]]
  /** Remote mode: the dropdown opened (empty text) or the text changed. */
  search: [query: string]
}>()

const open = ref(false)
const query = ref('')
const rootEl = ref<HTMLElement | null>(null)
const searchEl = ref<HTMLInputElement | null>(null)
const triggerEl = ref<HTMLButtonElement | null>(null)
const valueId = useId()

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
  if (open.value) close()
  else _openList()
}

function _openList(last = false) {
  if (props.disabled) return
  open.value = true
  query.value = ''
  if (props.remote) emit('search', '')
  const selected = filtered.value.findIndex(isSelected)
  highlightIndex.value = props.searchable ? -1 : selected >= 0 ? selected : last ? filtered.value.length - 1 : filtered.value.length ? 0 : -1
  nextTick(() => (props.searchable ? searchEl.value : listEl.value)?.focus())
}

function close(restoreFocus = false) {
  open.value = false
  query.value = ''
  _resetNavigation()
  if (restoreFocus && useTrigger.value) triggerEl.value?.focus()
}

function _handleFocusOut(event: FocusEvent) {
  if (rootEl.value?.contains(event.relatedTarget as Node | null)) return
  if (!useTrigger.value && props.creatable && !props.enterOnly && query.value.trim()) addTag(query.value)
  close()
}

function _handleEscape(event: KeyboardEvent) {
  if (event.isComposing || !open.value) return
  event.preventDefault()
  event.stopPropagation()
  close(true)
}

function _handleTriggerKey(event: KeyboardEvent) {
  if (props.disabled || event.isComposing) return
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    _openList(event.key === 'ArrowUp')
  }
}

watch(() => props.disabled, disabled => { if (disabled) close() })

// --- Single select ---

function select(opt: OptionRecord) {
  if (props.disabled) return
  emit('update:modelValue', opt[props.valueKey] as string)
  close(true)
}

function clearSelection(e: Event) {
  if (props.disabled || !props.clearable) return
  e.stopPropagation()
  if (props.multiple) {
    emit('update:modelValue', [])
  } else {
    emit('update:modelValue', '')
  }
  close(true)
}

// --- Multi: dropdown toggle ---

function toggleMultiOption(opt: OptionRecord) {
  if (props.disabled) return
  const value = opt[props.valueKey] as string
  const selected = props.modelValue as string[]
  if (selected.includes(value)) {
    emit('update:modelValue', selected.filter(v => v !== value))
  } else {
    emit('update:modelValue', [...selected, value])
  }
  // Keep dropdown open for multi-select
}

// --- Multi: inline tag-input ---

function addTag(value: string) {
  if (props.disabled) return
  const trimmed = value.trim().replace(/,/g, '')
  if (!trimmed) return
  const selected = props.modelValue as string[]
  if (selected.includes(trimmed)) return
  emit('update:modelValue', [...selected, trimmed])
  query.value = ''
  open.value = false
  _resetNavigation()
}

function removeTag(index: number) {
  if (props.disabled) return
  const selected = [...(props.modelValue as string[])]
  selected.splice(index, 1)
  emit('update:modelValue', selected)
  nextTick(() => searchEl.value?.focus())
}

// --- Shared ---

function isSelected(opt: OptionRecord): boolean {
  if (props.multiple) {
    return (props.modelValue as string[]).includes(opt[props.valueKey] as string)
  }
  return opt[props.valueKey] === props.modelValue
}

function isOptionDisabled(opt: OptionRecord): boolean {
  return Boolean(props.disabledKey && opt[props.disabledKey])
}

function selectOption(opt: OptionRecord) {
  if (isOptionDisabled(opt)) return
  if (isDropdownMulti.value) {
    toggleMultiOption(opt)
  } else if (props.multiple) {
    addTag(opt[props.valueKey] as string)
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
  if (props.remote) return result

  const pins = pinnedSet.value
  return result.filter(o =>
    pins.has(String(o[props.valueKey])) || String(o[props.labelKey]).toLowerCase().includes(q)
  )
})

const { listId, listEl, activeIndex: highlightIndex, activeId, optionId, _handleNavigation, _resetNavigation } = useListboxNavigation(() => filtered.value, o => String(o[props.labelKey]))
const listVisible = computed(() => open.value && (useTrigger.value || filtered.value.length > 0 || (props.remote && query.value.trim() !== '')))

function handleKeydown(event: KeyboardEvent) {
  if (props.disabled || event.isComposing) return
  const editable = event.target instanceof HTMLInputElement
  if (_handleNavigation(event, editable)) {
    open.value = true
    return
  }
  if (event.key === 'Enter' || (!editable && event.key === ' ') || (event.key === ',' && !useTrigger.value && !props.enterOnly)) {
    event.preventDefault()
    const option = filtered.value[highlightIndex.value]
    if (open.value && option) selectOption(option)
    else if (!useTrigger.value && props.creatable && query.value.trim()) addTag(query.value)
  } else if (event.key === 'Backspace' && !useTrigger.value && !props.enterOnly && !query.value) {
    const selected = props.modelValue as string[]
    if (selected.length) removeTag(selected.length - 1)
  }
}

function handleInput() {
  if (props.disabled) return
  _resetNavigation()
  if (props.remote) emit('search', query.value)
  if (props.multiple && !isDropdownMulti.value) {
    open.value = query.value.trim().length > 0
  }
}

function handleClickOutside(e: MouseEvent) {
  if (rootEl.value && !rootEl.value.contains(e.target as Node)) {
    if (props.multiple && !isDropdownMulti.value && props.creatable && !props.enterOnly && query.value.trim()) {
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
  <div ref="rootEl" class="search-select relative inline-flex" :class="{ 'w-full': fullWidth }" @focusout="_handleFocusOut" @keydown.esc="_handleEscape">

    <!-- === TRIGGER MODE (single + dropdown-multi) === -->
    <template v-if="useTrigger">
      <div class="select-trigger-row contents" :class="{ 'w-full': fullWidth }">
        <!-- Busy commits retain focus while disabled handlers prevent edits.
             A permanent/permission lock still uses native disabled behavior. -->
        <button
          ref="triggerEl"
          type="button"
          class="select-trigger"
          :class="[
            sz.trigger,
            fullWidth ? 'w-full justify-between' : '',
            open ? 'ring-admin-accent' : '',
            { 'has-clear': showClear },
          ]"
          :disabled="disabled && ariaBusy !== 'true'"
          :aria-disabled="disabled || undefined"
          :aria-label="ariaLabelledby ? undefined : ariaLabel"
          :aria-labelledby="ariaLabelledby ? `${ariaLabelledby} ${valueId}` : undefined"
          :aria-describedby="ariaDescribedby"
          :aria-busy="ariaBusy"
          :aria-invalid="ariaInvalid"
          aria-haspopup="listbox"
          :aria-expanded="listVisible"
          :aria-controls="listVisible ? listId : undefined"
          @keydown="_handleTriggerKey"
          @click="toggle"
        >
          <div v-if="triggerIcon" :class="[triggerIcon, sz.icon, hasValue ? 'text-admin-accent' : 'text-admin-muted']" class="shrink-0" />
          <span :id="valueId" :class="[hasValue ? 'text-admin-fg' : 'text-admin-muted', fullWidth ? 'min-w-0 truncate text-left' : '']">
            {{ selectedLabel || placeholder }}
          </span>
          <div
            class="i-carbon-chevron-down text-admin-muted shrink-0 transition-transform duration-150"
            :class="[sz.chevron, open ? 'rotate-180' : '']"
          />
        </button>
        <button
          v-if="showClear" type="button" :aria-label="t('ui.optionSelect.clear')"
          class="absolute right-1.5 top-1/2 -translate-y-1/2 inline-flex items-center justify-center rounded-full text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft"
          :class="sz.clear" @click="clearSelection"
        >&times;</button>
      </div>

      <!-- Dropdown -->
      <Transition name="ss-dropdown">
        <div
          v-if="open"
          class="absolute left-0 top-full mt-1 select-dropdown z-50 flex flex-col overflow-hidden"
          :class="[fullWidth ? 'w-full' : secondaryKey ? 'w-75' : 'w-56', sz.dropdown]"
        >
          <!-- Search input -->
          <div v-if="searchable" class="p-1 border-0 border-b border-solid border-admin-border">
            <div class="relative">
              <div class="i-carbon-search absolute top-1/2 -translate-y-1/2 text-admin-muted pointer-events-none" :class="sz.searchIcon" />
              <input
                ref="searchEl"
                v-model="query"
                type="text"
                role="combobox" aria-autocomplete="list" autocomplete="off"
                :aria-label="ariaLabelledby ? undefined : ariaLabel || placeholder" :aria-labelledby="ariaLabelledby"
                :aria-expanded="listVisible" :aria-controls="listVisible ? listId : undefined"
                :aria-activedescendant="listVisible ? activeId : undefined"
                :disabled="disabled"
                :placeholder="t('ui.searchSelect.searchPlaceholder')"
                class="w-full rounded-md border-none ring-1 ring-admin-border bg-admin-accent-soft text-admin-fg outline-none placeholder-admin-muted transition-colors focus:ring-admin-accent focus:bg-admin-surface"
                :class="sz.searchPad"
                @input="handleInput"
                @keydown="handleKeydown"
              >
            </div>
          </div>

          <!-- Options -->
          <div ref="listEl" :id="listId" role="listbox" :tabindex="searchable ? -1 : 0"
            :aria-label="ariaLabelledby ? undefined : ariaLabel || placeholder" :aria-labelledby="ariaLabelledby" :aria-multiselectable="multiple ? true : undefined"
            :aria-activedescendant="searchable ? undefined : activeId"
            class="max-h-48 overflow-y-auto p-1" @keydown="handleKeydown">
            <div
              v-for="(opt, i) in filtered"
              :key="String(opt[valueKey])"
              :id="optionId(i)" role="option" :aria-selected="isSelected(opt)"
              :aria-disabled="isOptionDisabled(opt) || undefined"
              class="rounded-md transition-colors"
              :class="[
                secondaryKey ? sz.optionSecondaryPad : sz.optionPad,
                isOptionDisabled(opt)
                  ? 'cursor-not-allowed text-admin-muted'
                  : i === highlightIndex
                    ? 'cursor-pointer bg-admin-accent-soft text-admin-accent-text'
                    : isSelected(opt)
                      ? 'cursor-pointer bg-admin-accent-soft text-admin-fg'
                      : 'cursor-pointer text-admin-fg hover:bg-admin-accent-soft',
                isSelected(opt) ? 'font-medium' : '',
              ]"
              @mousedown.prevent
              @click="selectOption(opt)"
              @mousemove="highlightIndex = i"
            >
              <div class="flex items-center justify-between">
                <span class="flex items-center gap-1.5">
                  <div v-if="iconKey && opt[iconKey]" :class="String(opt[iconKey])" class="text-admin-muted shrink-0" />
                  {{ opt[labelKey] }}
                  <slot name="optionSuffix" :option="opt" />
                </span>
                <div v-if="isSelected(opt)" class="i-carbon-checkmark text-[10px] text-admin-accent" />
              </div>
              <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-admin-muted mt-0.5" :class="iconKey && opt[iconKey] ? 'ml-5.5' : ''">{{ opt[secondaryKey] }}</div>
            </div>
            <EmptyState v-if="remote && loading" role="status" compact>{{ t('common.loading') }}</EmptyState>
            <EmptyState v-else-if="!filtered.length" role="status" compact>{{ t('ui.searchSelect.noResults') }}</EmptyState>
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
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-admin-accent-soft text-admin-accent-text font-medium"
          data-testid="tag-chip"
        >
          {{ tag }}
          <button
            type="button" :disabled="disabled" :aria-label="chipRemoveLabel ? chipRemoveLabel(tag) : `${t('ui.optionSelect.clear')}: ${tag}`"
            class="text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
            @click.stop="removeTag(i)"
          >&times;</button>
        </span>

        <div class="inline-search-input relative">
          <input
            ref="searchEl"
            v-model="query"
            type="text"
            role="combobox" aria-autocomplete="list" autocomplete="off"
            :disabled="disabled"
            :aria-expanded="listVisible" :aria-controls="listVisible ? listId : undefined"
            :aria-activedescendant="listVisible ? activeId : undefined"
            name="search"
            :placeholder="placeholder"
            :aria-label="ariaLabel || placeholder"
            :aria-describedby="ariaDescribedby"
            :aria-busy="ariaBusy"
            :aria-invalid="ariaInvalid"
            class="border-none outline-none bg-transparent text-sm text-admin-fg placeholder-admin-muted w-28 py-0.5"
            @input="handleInput"
            @keydown="handleKeydown"
          >

          <!-- Autocomplete dropdown -->
          <Transition name="ss-dropdown">
            <div
              v-if="listVisible"
              ref="listEl" :id="listId" role="listbox" :aria-label="ariaLabel || placeholder"
              aria-multiselectable="true"
              class="absolute left-0 top-full mt-1 select-dropdown z-40 p-1 max-h-48 overflow-y-auto"
              :class="[fullWidth ? 'w-full' : secondaryKey ? 'w-75' : 'w-56', sz.dropdown]"
            >
              <div
                v-for="(opt, i) in filtered"
                :key="String(opt[valueKey])"
                :id="optionId(i)" role="option" :aria-selected="isSelected(opt)"
                :aria-disabled="isOptionDisabled(opt) || undefined"
                class="rounded-md transition-colors"
                :class="[
                  secondaryKey ? sz.optionSecondaryPad : sz.optionPad,
                  isOptionDisabled(opt)
                    ? 'cursor-not-allowed text-admin-muted'
                    : i === highlightIndex ? 'cursor-pointer bg-admin-accent-soft text-admin-accent-text' : 'cursor-pointer text-admin-fg hover:bg-admin-accent-soft',
                ]"
                @mousedown.prevent
                @click="selectOption(opt)"
                @mousemove="highlightIndex = i"
              >
                <div class="flex items-center justify-between">
                  <span class="flex items-center gap-1.5">
                    <div v-if="iconKey && opt[iconKey]" :class="String(opt[iconKey])" class="text-admin-muted shrink-0" />
                    {{ opt[labelKey] }}
                    <slot name="optionSuffix" :option="opt" />
                  </span>
                </div>
                <div v-if="secondaryKey && opt[secondaryKey] != null" class="text-[10px] text-admin-muted mt-0.5" :class="iconKey && opt[iconKey] ? 'ml-5.5' : ''">{{ opt[secondaryKey] }}</div>
              </div>
              <EmptyState v-if="remote && loading" role="status" compact>{{ t('common.loading') }}</EmptyState>
              <EmptyState v-else-if="remote && !filtered.length" role="status" compact>{{ t('ui.searchSelect.noResults') }}</EmptyState>
            </div>
          </Transition>
        </div>
      </div>
    </template>

  </div>
</template>

<style scoped>
.has-clear { padding-right: 2rem; }

/* A dialog clips overlays at its scroll boundary. Keep the picker in its layout. */
dialog .search-select {
  flex-direction: column;
  max-width: 100%;
}
dialog .select-trigger-row {
  position: relative;
  display: flex;
  align-self: flex-start;
  max-width: 100%;
}
dialog .select-dropdown {
  position: static;
  max-width: 100%;
}
dialog .inline-search-input { display: contents; }
dialog .inline-search-input > .select-dropdown { flex-basis: 100%; }

.ss-dropdown-enter-active { transition: opacity 0.15s ease-out, transform 0.15s ease-out; }
.ss-dropdown-leave-active { transition: opacity 0.1s ease-in, transform 0.1s ease-in; }
.ss-dropdown-enter-from { opacity: 0; transform: translateY(-4px); }
.ss-dropdown-leave-to { opacity: 0; transform: translateY(-2px); }
</style>
