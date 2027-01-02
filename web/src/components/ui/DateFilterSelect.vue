<script setup lang="ts">
import { computed, inject, ref, useId, watch } from 'vue'
import { useListbox, usePopover } from 'mood-web/vue'
import { useI18n } from 'vue-i18n'
import type { useDateFilter } from '@/composables/useDateFilter'

/**
 * A filter button for a date preset and a custom range, on mood-web's popover and listbox. The panel holds a listbox
 * of the presets (arrow keys choose, Enter or a click chooses and closes) and, below it and outside the listbox, two
 * date inputs that Tab reaches from the list. A complete range closes the panel; Escape closes it and returns focus
 * to the button. The button shows the range, else the chosen preset, else the placeholder. Inside a filter sheet the
 * presets are chips with the date inputs below them.
 */
const props = defineProps<{
  filter: ReturnType<typeof useDateFilter>
  placeholder: string
  /** Heading above the two date inputs. */
  rangeLabel: string
  icon?: string
  /** Accessible name of the control, read before the chosen preset. */
  ariaLabel?: string
}>()

const { t } = useI18n()
const inSheet = inject<boolean>('filter-sheet', false)
const { preset, customFrom, customTo } = props.filter

const trigger = ref<HTMLButtonElement | null>(null)
const panel = ref<HTMLElement | null>(null)
const list = ref<HTMLElement | null>(null)
const nameId = useId()
const triggerId = useId()

const { controller: popover, isOpen } = usePopover(panel, trigger, () => ({
  placement: 'bottom-start' as const,
  initialFocus: list.value ?? ('first' as const),
}))

const { controller: listbox } = useListbox(list, () => ({
  selected: preset.value ? [preset.value] : [],
  onChange(values: string[]) { preset.value = values[0] ?? '' },
}))

watch(preset, value => { listbox.value?.setSelected(value ? [value] : []) })

const shownLabel = computed(() => props.filter.label.value ?? props.filter.presets.find(p => p.value === preset.value)?.label ?? '')
const hasValue = computed(() => props.filter.active.value)

function closeToTrigger() {
  popover.value?.close()
  trigger.value?.focus()
}

// mood-web's listbox chooses on arrow keys, Space and click; Enter chooses the highlighted preset and closes.
// The list cancels the Enter keydown: focus is on the button by the time the keydown ends, and the browser's
// Enter activation would click it and its popovertarget would reopen the panel.
function chooseActive() {
  const active = listbox.value?.active
  if (active) preset.value = active
  closeToTrigger()
}

function onCustomRangeChange() {
  if (props.filter.applyCustomRange()) closeToTrigger()
}

function clear(event: Event) {
  event.stopPropagation()
  props.filter.clear()
  closeToTrigger()
}

function chooseChip(value: string) {
  preset.value = value === preset.value ? '' : value
}

function openFromKey() {
  if (!popover.value?.isOpen) popover.value?.open()
}

const dateInput = 'flex-1 min-w-0 px-1.5 py-1 text-[11px] rounded border border-admin-border outline-none focus:border-admin-accent bg-admin-surface text-admin-fg'
</script>

<template>
  <div v-if="inSheet" class="w-full">
    <div class="text-[11px] font-semibold text-admin-muted uppercase tracking-wide mb-1.5">{{ placeholder }}</div>
    <div class="flex flex-wrap gap-1.5" role="group" :aria-label="placeholder">
      <button
        v-for="opt in filter.presets"
        :key="opt.value"
        type="button"
        class="px-2.5 py-1.5 rounded-full text-xs ring-1 cursor-pointer transition-colors"
        :class="opt.value === preset
          ? 'bg-admin-accent-soft ring-admin-accent text-admin-accent-text font-medium'
          : 'bg-admin-surface ring-admin-border text-admin-muted hover:ring-admin-border hover:bg-admin-accent-soft'"
        :aria-pressed="opt.value === preset"
        @click="chooseChip(opt.value)"
      >{{ opt.label }}</button>
    </div>
    <div class="mt-2.5 pt-2 border-t border-admin-border">
      <div class="text-[11px] text-admin-muted font-medium mb-1.5">{{ rangeLabel }}</div>
      <div class="flex items-center gap-1.5">
        <input v-model="customFrom" data-search type="date" :class="dateInput" @change="props.filter.applyCustomRange()">
        <span class="text-admin-muted text-[10px]">–</span>
        <input v-model="customTo" data-search type="date" :class="dateInput" @change="props.filter.applyCustomRange()">
      </div>
    </div>
  </div>

  <div v-else class="relative inline-flex">
    <span v-if="ariaLabel" :id="nameId" class="sr-only">{{ ariaLabel }}</span>
    <button
      :id="triggerId"
      ref="trigger"
      type="button"
      :aria-labelledby="ariaLabel ? `${nameId} ${triggerId}` : undefined"
      aria-haspopup="dialog"
      class="select-trigger text-xs px-2 py-1 gap-1 h-7.5"
      :class="[isOpen ? 'ring-admin-accent' : '', { 'has-clear': hasValue }]"
      @keydown.down.prevent="openFromKey"
    >
      <div v-if="icon" :class="[icon, 'text-xs', hasValue ? 'text-admin-accent' : 'text-admin-muted']" class="shrink-0" />
      <span :class="hasValue ? 'text-admin-fg' : 'text-admin-muted'">{{ shownLabel || placeholder }}</span>
      <div class="i-carbon-chevron-down text-admin-muted shrink-0 transition-transform duration-150 text-[10px]" :class="isOpen ? 'rotate-180' : ''" />
    </button>
    <button
      v-if="hasValue" type="button" :aria-label="t('ui.optionSelect.clear')"
      class="absolute right-1.5 top-1/2 -translate-y-1/2 inline-flex items-center justify-center rounded-full text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft w-4.5 h-4.5 text-xs"
      @click="clear"
    >&times;</button>

    <div ref="panel" role="dialog" :aria-label="ariaLabel || placeholder" class="select-dropdown dfs-panel p-1 text-xs" @keydown.esc.stop="closeToTrigger">
      <div ref="list" :aria-label="ariaLabel || placeholder" class="max-h-[12.5rem] overflow-y-auto" @keydown.enter.prevent="chooseActive">
        <div
          v-for="opt in filter.presets"
          :key="opt.value"
          role="option"
          :data-value="opt.value"
          class="dfs-option flex items-center gap-2 rounded-md cursor-pointer transition-colors whitespace-nowrap text-admin-fg px-2.5 py-1.5"
          @click="closeToTrigger"
        >
          <div
            class="shrink-0 transition-colors text-sm"
            :class="opt.value === preset ? 'i-carbon-radio-button-checked text-admin-accent' : 'i-carbon-radio-button text-admin-muted'"
          />
          <span :class="opt.value === preset ? 'font-medium' : ''">{{ opt.label }}</span>
        </div>
      </div>
      <div class="border-t border-admin-border mt-1 pt-1">
        <div class="px-2.5 pb-1">
          <div class="text-[11px] text-admin-muted font-medium mb-1.5">{{ rangeLabel }}</div>
          <div class="flex items-center gap-1.5">
            <input v-model="customFrom" data-search type="date" :class="dateInput" @change="onCustomRangeChange">
            <span class="text-admin-muted text-[10px]">–</span>
            <input v-model="customTo" data-search type="date" :class="dateInput" @change="onCustomRangeChange">
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.has-clear { padding-right: 2rem; }
.dfs-panel { margin: 0; }
.dfs-option[data-active] { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
</style>
