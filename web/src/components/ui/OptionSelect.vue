<script setup lang="ts">
import { ref, computed, inject, nextTick, watch, useId } from 'vue'
import { useCombobox } from 'mood-web/vue'
import { useI18n } from 'vue-i18n'

export interface SelectOption {
  value: string
  label: string
  icon?: string
  /** Shown but not choosable; the arrow keys skip it. */
  disabled?: boolean
}

/**
 * A select on mood-web's select-only combobox: the trigger button and the list of options get their roles, the open
 * and highlight state, the keys, typeahead and Escape from it, and the list is a popover placed under the trigger,
 * at least as wide as it. Inside a filter sheet the options are shown as chips instead. A choice emits
 * `update:modelValue`. In the list, choosing the chosen option again keeps it and the clear button clears (unless
 * `clearable` is off); as a chip in a filter sheet, pressing the chosen chip clears it. The list opens with the chosen
 * option highlighted and with nothing highlighted when nothing is chosen, so Tab leaving it changes nothing.
 */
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
  /** Accessible name of the control, read before the chosen option. */
  ariaLabel?: string
}>(), {
  placeholder: 'Select...',
  label: '',
  icon: '',
  size: 'md',
  clearable: true,
  disabled: false,
  ariaLabel: '',
})

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const { t } = useI18n()

const inSheet = inject<boolean>('filter-sheet', false)

const triggerEl = ref<HTMLButtonElement | null>(null)
const listEl = ref<HTMLElement | null>(null)
const nameId = useId()
const triggerId = useId()

function chooseChip(value: string) {
  emit('update:modelValue', props.clearable && value === props.modelValue ? '' : value)
}

const { controller, isOpen } = useCombobox(triggerEl, listEl, () => ({
  selected: props.modelValue || undefined,
  // With nothing chosen the list opens with nothing highlighted, so a Tab that leaves it picks nothing. mood-web's
  // 'none' also skips the chosen option, so that one is highlighted again once the list is shown.
  autoHighlight: 'none' as const,
  onToggle(open: boolean) { if (open && props.modelValue) controller.value?.setActive(props.modelValue) },
  onSelect(value: string) {
    if (value !== props.modelValue) emit('update:modelValue', value)
    // The parent decides the value: show what it passes back, also when it keeps the old one.
    nextTick(() => controller.value?.setSelected(props.modelValue || null))
  },
}))

watch(() => props.modelValue, value => controller.value?.setSelected(value || null))
watch(() => props.disabled, disabled => { if (disabled) close() })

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

function close() { controller.value?.close() }

function clear(event: Event) {
  event.stopPropagation()
  if (props.disabled || !props.clearable) return
  emit('update:modelValue', '')
  close()
  triggerEl.value?.focus()
}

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
    <div class="flex flex-wrap gap-1.5" role="group" :aria-label="placeholder">
      <button
        v-for="opt in options"
        :key="opt.value"
        type="button"
        class="px-2.5 py-1.5 rounded-full text-xs ring-1 cursor-pointer transition-colors"
        :class="opt.value === modelValue
          ? 'bg-admin-accent-soft ring-admin-accent text-admin-accent font-medium'
          : 'bg-admin-surface ring-admin-border text-admin-muted hover:ring-admin-border hover:bg-admin-accent-soft'"
        :aria-pressed="opt.value === modelValue"
        :disabled="disabled"
        @click="chooseChip(opt.value)"
      >{{ opt.label }}</button>
    </div>
    <!-- Footer (e.g. custom date range) -->
    <div v-if="$slots.footer" class="mt-2.5 pt-2 border-t border-admin-border">
      <slot name="footer" />
    </div>
  </div>

  <!-- ══ Dropdown mode (default) ══ -->
  <div v-else class="relative inline-flex">
    <span v-if="ariaLabel" :id="nameId" class="sr-only">{{ ariaLabel }}</span>
    <button
      :id="triggerId"
      ref="triggerEl"
      type="button"
      :aria-labelledby="ariaLabel ? `${nameId} ${triggerId}` : undefined"
      class="select-trigger"
      :class="[sz.trigger, isOpen ? 'ring-admin-accent' : '', { 'has-clear': showClear }]"
      :disabled="disabled"
    >
      <div
        v-if="selectedIcon"
        :class="[selectedIcon, sz.icon, hasValue ? 'text-admin-accent' : 'text-admin-muted']"
        class="shrink-0"
      />
      <span :class="hasValue ? 'text-admin-fg' : 'text-admin-muted'">
        {{ selectedLabel || placeholder }}
      </span>
      <div
        class="i-carbon-chevron-down text-admin-muted shrink-0 transition-transform duration-150"
        :class="[sz.chevron, isOpen ? 'rotate-180' : '']"
      />
    </button>
    <button
      v-if="showClear" type="button" :aria-label="t('ui.optionSelect.clear')"
      class="absolute right-1.5 top-1/2 -translate-y-1/2 inline-flex items-center justify-center rounded-full text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft"
      :class="sz.clear" @click="clear"
    >&times;</button>

    <div
      ref="listEl"
      :aria-label="ariaLabel || placeholder"
      class="select-dropdown os-list p-1 overflow-y-auto"
      :class="[sz.dropdown, $slots.footer ? 'max-h-96' : 'max-h-[12.5rem]']"
    >
      <div
        v-for="opt in options"
        :key="opt.value"
        role="option"
        :data-value="opt.value"
        :aria-disabled="opt.disabled ? 'true' : undefined"
        class="os-option flex items-center gap-2 rounded-md cursor-pointer transition-colors whitespace-nowrap text-admin-fg"
        :class="sz.optionPad"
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

      <!-- Footer slot (e.g. custom date range); the page stops mousedown in it so its inputs take focus -->
      <div v-if="$slots.footer" class="border-t border-admin-border mt-1 pt-1">
        <div class="px-2.5 pb-1">
          <slot name="footer" />
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.has-clear { padding-right: 2rem; }
.os-list { margin: 0; }
.os-option[aria-disabled="true"] { opacity: .5; cursor: default; }
.os-option[data-active] { background: var(--admin-accent-soft); color: var(--admin-accent); }
</style>
