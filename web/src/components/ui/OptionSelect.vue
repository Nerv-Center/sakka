<script setup lang="ts">
import { ref, computed, inject, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'

export interface SelectOption {
  value: string
  label: string
  icon?: string
}

const props = withDefaults(defineProps<{
  modelValue: string
  options: SelectOption[]
  placeholder?: string
  /** Override trigger label (e.g. for custom range display) */
  label?: string
  icon?: string
  size?: 'sm' | 'md' | 'lg'
  clearable?: boolean
  disabled?: boolean
}>(), {
  placeholder: 'Select...',
  label: '',
  icon: '',
  size: 'md',
  clearable: true,
  disabled: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const { t } = useI18n()

const inSheet = inject<boolean>('filter-sheet', false)

const open = ref(false)
const highlightIndex = ref(-1)
const rootEl = ref<HTMLElement | null>(null)
const triggerEl = ref<HTMLButtonElement | null>(null)

const selectedLabel = computed(() => {
  if (props.label) return props.label
  const opt = props.options.find(o => o.value === props.modelValue)
  return opt ? opt.label : ''
})

const selectedIcon = computed(() => {
  if (props.modelValue) {
    const opt = props.options.find(o => o.value === props.modelValue)
    if (opt?.icon) return opt.icon
  }
  return props.icon
})

const hasValue = computed(() => !!props.modelValue)
const showClear = computed(() => props.clearable && hasValue.value && !props.disabled)

function toggle() {
  if (props.disabled) return
  if (open.value) {
    close()
  } else {
    open.value = true
    highlightIndex.value = props.options.findIndex(o => o.value === props.modelValue)
  }
}

function close() {
  open.value = false
  highlightIndex.value = -1
}

function select(opt: SelectOption) {
  emit('update:modelValue', opt.value === props.modelValue ? '' : opt.value)
  if (!inSheet) {
    close()
    triggerEl.value?.focus()
  }
}

function clear(e: Event) {
  e.stopPropagation()
  emit('update:modelValue', '')
  close()
}

function handleKeydown(e: KeyboardEvent) {
  if (!open.value) {
    if (e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') {
      e.preventDefault()
      toggle()
    }
    return
  }
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    highlightIndex.value = Math.min(highlightIndex.value + 1, props.options.length - 1)
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    highlightIndex.value = Math.max(highlightIndex.value - 1, 0)
  } else if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault()
    if (highlightIndex.value >= 0) {
      select(props.options[highlightIndex.value]!)
    }
  } else if (e.key === 'Escape') {
    close()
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

// --- Size config (matches SearchSelect) ---

const sz = computed(() => {
  switch (props.size) {
    case 'sm': return {
      trigger: 'text-[11px] px-1.5 py-0.5 gap-1 h-6.5',
      icon: 'text-[11px]',
      chevron: 'text-[9px]',
      clear: 'w-4 h-4 text-xs',
      dropdown: 'text-[11px]',
      optionPad: 'px-2.5 py-1',
      radio: 'text-sm',
    }
    case 'lg': return {
      trigger: 'text-sm px-2.5 py-1.5 gap-1.5 h-9',
      icon: 'text-sm',
      chevron: 'text-[11px]',
      clear: 'w-5 h-5 text-sm',
      dropdown: 'text-sm',
      optionPad: 'px-3 py-2',
      radio: 'text-base',
    }
    default: return {
      trigger: 'text-xs px-2 py-1 gap-1 h-7.5',
      icon: 'text-xs',
      chevron: 'text-[10px]',
      clear: 'w-4.5 h-4.5 text-xs',
      dropdown: 'text-xs',
      optionPad: 'px-2.5 py-1.5',
      radio: 'text-sm',
    }
  }
})
</script>

<template>
  <!-- ══ Chip mode (inside FilterSheet) ══ -->
  <div v-if="inSheet" class="w-full">
    <div class="text-[11px] font-semibold text-admin-muted uppercase tracking-wide mb-1.5">{{ placeholder }}</div>
    <div class="flex flex-wrap gap-1.5">
      <button
        v-for="opt in options"
        :key="opt.value"
        type="button"
        class="px-2.5 py-1.5 rounded-full text-xs ring-1 cursor-pointer transition-colors"
        :class="opt.value === modelValue
          ? 'bg-admin-accent-soft ring-admin-accent text-admin-accent font-medium'
          : 'bg-admin-surface ring-admin-border text-admin-muted hover:ring-admin-border hover:bg-admin-accent-soft'"
        @click="select(opt)"
      >{{ opt.label }}</button>
    </div>
    <!-- Footer (e.g. custom date range) -->
    <div v-if="$slots.footer" class="mt-2.5 pt-2 border-t border-admin-border">
      <slot name="footer" />
    </div>
  </div>

  <!-- ══ Dropdown mode (default) ══ -->
  <div v-else ref="rootEl" class="relative inline-flex">
    <button
      ref="triggerEl"
      type="button"
      class="select-trigger"
      :class="[sz.trigger, open ? 'ring-admin-accent' : '']"
      :disabled="disabled"
      @click="toggle"
      @keydown="handleKeydown"
    >
      <div
        v-if="selectedIcon"
        :class="[selectedIcon, sz.icon, hasValue ? 'text-admin-accent' : 'text-admin-muted']"
        class="shrink-0"
      />
      <span :class="hasValue ? 'text-admin-fg' : 'text-admin-muted'">
        {{ selectedLabel || placeholder }}
      </span>
      <span
        v-if="showClear"
        role="button"
        tabindex="-1"
        class="shrink-0 inline-flex items-center justify-center rounded-full text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft transition-colors"
        :class="sz.clear"
        :title="t('ui.optionSelect.clear')"
        @click="clear"
        @mousedown.prevent
      >&times;</span>
      <div
        class="i-carbon-chevron-down text-admin-muted shrink-0 transition-transform duration-150"
        :class="[sz.chevron, open ? 'rotate-180' : '']"
      />
    </button>

    <Transition name="os-dropdown">
      <div
        v-if="open"
        class="absolute left-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-lg z-50 p-1 min-w-full w-max"
        :class="sz.dropdown"
        style="box-shadow: 0 4px 16px rgba(0,0,0,0.08), 0 1px 3px rgba(0,0,0,0.04);"
      >
        <div
          v-for="(opt, i) in options"
          :key="opt.value"
          class="flex items-center gap-2 rounded-md cursor-pointer transition-colors whitespace-nowrap"
          :class="[
            sz.optionPad,
            i === highlightIndex
              ? 'bg-admin-accent-soft text-admin-accent'
              : 'text-admin-fg hover:bg-admin-accent-soft',
          ]"
          @mousedown.prevent="select(opt)"
        >
          <div
            class="shrink-0 transition-colors"
            :class="[
              sz.radio,
              opt.value === modelValue
                ? 'i-carbon-radio-button-checked text-admin-accent'
                : 'i-carbon-radio-button text-admin-muted',
            ]"
          />
          <span :class="opt.value === modelValue ? 'font-medium' : ''">{{ opt.label }}</span>
        </div>

        <!-- Footer slot (e.g. custom date range) -->
        <template v-if="$slots.footer">
          <div class="border-t border-admin-border mt-1 pt-1">
            <div class="px-2.5 pb-1">
              <slot name="footer" />
            </div>
          </div>
        </template>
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
