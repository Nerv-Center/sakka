<script setup lang="ts">
import { ref, computed, inject, nextTick, watch, onMounted, onUnmounted } from 'vue'
import { useListboxNavigation } from '@/composables/useListboxNavigation'
import { useI18n } from 'vue-i18n'
import type { SelectOption } from './OptionSelect.vue'

const props = withDefaults(defineProps<{
  modelValue: string[]
  options: SelectOption[]
  placeholder?: string
  size?: 'sm' | 'md' | 'lg'
  /** Trigger label when nothing is selected. Defaults to "All". */
  allLabel?: string
  disabled?: boolean
}>(), {
  placeholder: 'Select...',
  size: 'md',
  disabled: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: string[]]
}>()

const { t } = useI18n()

const inSheet = inject<boolean>('filter-sheet', false)

const open = ref(false)
const { listId, listEl, activeIndex: highlightIndex, activeId, optionId, _handleNavigation, _resetNavigation } = useListboxNavigation(() => props.options, o => o.label)
const rootEl = ref<HTMLElement | null>(null)
const triggerEl = ref<HTMLButtonElement | null>(null)

function isSelected(value: string) {
  return props.modelValue.includes(value)
}

const selectedLabel = computed(() => {
  const n = props.modelValue.length
  if (n === 0) return props.allLabel ?? 'All'
  if (n === 1) {
    const opt = props.options.find(o => o.value === props.modelValue[0])
    return opt ? opt.label : props.modelValue[0]!
  }
  return `${n} selected`
})

function toggle() {
  if (props.disabled) return
  if (open.value) close()
  else _openList()
}

function _openList(last = false) {
  if (props.disabled) return
  open.value = true
  const selected = props.options.findIndex(o => o.value === props.modelValue[0])
  highlightIndex.value = selected >= 0 ? selected : last ? props.options.length - 1 : props.options.length ? 0 : -1
  nextTick(() => listEl.value?.focus())
}

function close(restoreFocus = false) {
  open.value = false
  _resetNavigation()
  if (restoreFocus) triggerEl.value?.focus()
}

watch(() => props.disabled, disabled => { if (disabled) close() })

function _handleFocusOut(event: FocusEvent) {
  if (!rootEl.value?.contains(event.relatedTarget as Node | null)) close()
}

function _handleEscape(event: KeyboardEvent) {
  if (event.isComposing || !open.value) return
  event.preventDefault()
  event.stopPropagation()
  close(true)
}

function select(opt: SelectOption) {
  if (props.disabled) return
  emit('update:modelValue', isSelected(opt.value)
    ? props.modelValue.filter(v => v !== opt.value)
    : [...props.modelValue, opt.value])
}

function clearAll() {
  if (props.disabled) return
  emit('update:modelValue', [])
}

function handleKeydown(event: KeyboardEvent) {
  if (props.disabled || event.isComposing) return
  if (!open.value) {
    if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(event.key)) {
      event.preventDefault()
      _openList(event.key === 'ArrowUp')
    }
    return
  }
  if (_handleNavigation(event)) return
  if (event.key === 'Enter' || event.key === ' ') {
    event.preventDefault()
    const option = props.options[highlightIndex.value]
    if (option) select(option)
  }
}

function handleClickOutside(e: MouseEvent) {
  if (rootEl.value && !rootEl.value.contains(e.target as Node)) {
    if (open.value) close()
  }
}

onMounted(() => document.addEventListener('mousedown', handleClickOutside))
onUnmounted(() => document.removeEventListener('mousedown', handleClickOutside))

defineExpose({ close })

// --- Size config (matches OptionSelect/SearchSelect) ---

const sz = computed(() => {
  switch (props.size) {
    case 'sm': return {
      trigger: 'text-[11px] px-1.5 py-0.5 gap-1 h-6.5',
      chevron: 'text-[9px]',
      dropdown: 'text-[11px]',
      optionPad: 'px-2.5 py-1',
      checkbox: 'text-sm',
    }
    case 'lg': return {
      trigger: 'text-sm px-2.5 py-1.5 gap-1.5 h-9',
      chevron: 'text-[11px]',
      dropdown: 'text-sm',
      optionPad: 'px-3 py-2',
      checkbox: 'text-base',
    }
    default: return {
      trigger: 'text-xs px-2 py-1 gap-1 h-7.5',
      chevron: 'text-[10px]',
      dropdown: 'text-xs',
      optionPad: 'px-2.5 py-1.5',
      checkbox: 'text-sm',
    }
  }
})
</script>

<template>
  <!-- ══ Chip mode (inside FilterSheet) ══ -->
  <div v-if="inSheet" class="w-full">
    <div class="text-[11px] font-semibold text-admin-muted uppercase tracking-wide mb-1.5">{{ placeholder }}</div>
    <div class="flex flex-wrap gap-1.5" role="group" :aria-label="placeholder">
      <button
        v-for="opt in options"
        :key="opt.value"
        type="button"
        class="px-2.5 py-1.5 rounded-full text-xs ring-1 cursor-pointer transition-colors"
        :class="isSelected(opt.value)
          ? 'bg-admin-accent-soft ring-admin-accent text-admin-accent-text font-medium'
          : 'bg-admin-surface ring-admin-border text-admin-muted hover:ring-admin-border hover:bg-admin-accent-soft'"
        :aria-pressed="isSelected(opt.value)"
        :disabled="disabled"
        @click="select(opt)"
      >{{ opt.label }}</button>
    </div>
  </div>

  <!-- ══ Dropdown mode (default) ══ -->
  <div v-else ref="rootEl" class="relative inline-flex" @focusout="_handleFocusOut" @keydown.esc="_handleEscape">
    <button
      ref="triggerEl"
      type="button"
      class="select-trigger"
      :class="[sz.trigger, open ? 'ring-admin-accent' : '']"
      :disabled="disabled"
      aria-haspopup="listbox"
      :aria-expanded="open"
      :aria-controls="open ? listId : undefined"
      @click="toggle"
      @keydown="handleKeydown"
    >
      <span :class="modelValue.length ? 'text-admin-fg' : 'text-admin-muted'">
        {{ selectedLabel }}
      </span>
      <div
        class="i-carbon-chevron-down text-admin-muted shrink-0 transition-transform duration-150"
        :class="[sz.chevron, open ? 'rotate-180' : '']"
      />
    </button>

    <Transition name="os-dropdown">
      <div
        v-if="open"
        class="absolute left-0 top-full mt-1 select-dropdown z-50 p-1 min-w-full w-max"
        :class="sz.dropdown"
      >
        <div ref="listEl" :id="listId" role="listbox" tabindex="0" :aria-label="placeholder"
          :aria-activedescendant="activeId"
          aria-multiselectable="true"
          class="max-h-48 overflow-y-auto" @keydown="handleKeydown">
          <div
            v-for="(opt, i) in options"
            :key="opt.value"
            :id="optionId(i)"
            role="option"
            :aria-selected="isSelected(opt.value)"
            data-testid="ms-option"
            class="flex items-center gap-2 rounded-md cursor-pointer transition-colors whitespace-nowrap"
            :class="[
              sz.optionPad,
              i === highlightIndex
                ? 'bg-admin-accent-soft text-admin-accent-text'
                : 'text-admin-fg hover:bg-admin-accent-soft',
            ]"
            @mousedown.prevent
            @click="select(opt)"
            @mousemove="highlightIndex = i"
          >
            <div
              class="shrink-0 transition-colors"
              :class="[
                sz.checkbox,
                isSelected(opt.value)
                  ? 'i-carbon-checkbox-checked-filled text-admin-accent'
                  : 'i-carbon-checkbox text-admin-muted',
              ]"
            />
            <span :class="isSelected(opt.value) ? 'font-medium' : ''">{{ opt.label }}</span>
          </div>
        </div>

        <!-- Footer: clear affordance + selection count -->
        <div class="flex items-center justify-between gap-3 border-t border-admin-border mt-1 pt-1 px-2.5 pb-0.5">
          <span class="text-admin-muted">{{ modelValue.length }} of {{ options.length }}</span>
          <button
            type="button"
            data-testid="ms-clear"
            class="text-admin-accent font-medium cursor-pointer hover:underline"
            :disabled="disabled"
            @click="clearAll"
          >{{ t('ui.optionSelect.clear') }}</button>
        </div>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.os-dropdown-enter-active { transition: opacity 0.15s ease-out, transform 0.15s ease-out; }
.os-dropdown-leave-active { transition: opacity 0.1s ease-in, transform 0.1s ease-in; }
.os-dropdown-enter-from { opacity: 0; transform: translateY(-4px); }
.os-dropdown-leave-to { opacity: 0; transform: translateY(-2px); }
</style>
