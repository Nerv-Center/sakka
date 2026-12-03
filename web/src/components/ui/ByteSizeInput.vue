<script setup lang="ts">
/**
 * A size in bytes typed as a number with an MB or GB unit. `null` or 0
 * reads as no limit and shows an empty input with the placeholder.
 *
 * The value is emitted on change (Enter or blur) and when the unit
 * changes, not on every keystroke, so a caller that saves each emitted
 * value saves once per edit. A cleared input emits `null`.
 *
 * Text that is not a size (unreadable, negative, or a positive number
 * below one byte) emits no value: the input keeps the text, is marked
 * invalid, and `update:invalid` tells the caller until the text is fixed
 * or the value changes from outside.
 */
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import OptionSelect from './OptionSelect.vue'

type Unit = 'MB' | 'GB'

const UNIT_BYTES: Record<Unit, number> = { MB: 1048576, GB: 1073741824 }
const UNIT_OPTIONS = [
  { value: 'MB', label: 'MB' },
  { value: 'GB', label: 'GB' },
]

defineOptions({ inheritAttrs: false })

const props = withDefaults(defineProps<{
  modelValue: number | null
  /** Lowest value in bytes, set as the input's `min` in the shown unit. */
  min?: number
  disabled?: boolean
  invalid?: boolean
  placeholder?: string
  /** Unit shown while the value is unset. */
  emptyUnit?: Unit
}>(), { min: 0, disabled: false, invalid: false, placeholder: '', emptyUnit: 'GB' })

const emit = defineEmits<{ 'update:modelValue': [value: number | null], 'update:invalid': [invalid: boolean] }>()
const { t } = useI18n()

const isSet = (bytes: number | null): bytes is number => bytes !== null && bytes > 0
const unitFor = (bytes: number | null): Unit => {
  if (!isSet(bytes)) return props.emptyUnit
  return bytes % UNIT_BYTES.GB === 0 ? 'GB' : 'MB'
}
const textFor = (bytes: number | null, u: Unit) => (isSet(bytes) ? String(Number((bytes / UNIT_BYTES[u]).toFixed(2))) : '')

const unit = ref<Unit>(unitFor(props.modelValue))
const text = ref(textFor(props.modelValue, unit.value))

/** The typed text is not a size; nothing was emitted for it. */
const textInvalid = ref(false)

function setTextInvalid(next: boolean) {
  if (textInvalid.value === next) return
  textInvalid.value = next
  emit('update:invalid', next)
}

watch(() => props.modelValue, (bytes) => {
  // An unset value keeps the unit picked for the next number.
  if (isSet(bytes)) unit.value = unitFor(bytes)
  text.value = textFor(bytes, unit.value)
  setTextInvalid(false)
})

const minInUnit = computed(() => props.min / UNIT_BYTES[unit.value])

/** The typed number in bytes, `null` for an empty input, `undefined` for
 *  text that is not a size: not a number, negative, or a positive number
 *  that rounds to 0 bytes. */
function typedBytes(raw: string, u: Unit): number | null | undefined {
  const trimmed = raw.trim()
  if (trimmed === '') return null
  const n = Number(trimmed)
  if (!Number.isFinite(n) || n < 0) return undefined
  const bytes = Math.round(n * UNIT_BYTES[u])
  return n > 0 && bytes === 0 ? undefined : bytes
}

/** Emits the bytes for `raw`, or marks the input invalid and emits none. */
function emitTyped(raw: string, u: Unit, unreadable = false) {
  const bytes = unreadable ? undefined : typedBytes(raw, u)
  setTextInvalid(bytes === undefined)
  if (bytes !== undefined) emit('update:modelValue', bytes)
}

function onInput(e: Event) {
  text.value = (e.target as HTMLInputElement).value
}

function onChange(e: Event) {
  if (props.disabled) return
  const input = e.target as HTMLInputElement
  emitTyped(input.value, unit.value, input.validity?.badInput === true)
}

function onUnit(next: string) {
  if (props.disabled || (next !== 'MB' && next !== 'GB') || next === unit.value) return
  unit.value = next
  // Empty or unreadable text (the browser reports both as '') has
  // nothing to convert; an unreadable text stays marked.
  if (text.value.trim() !== '') emitTyped(text.value, next)
}
</script>

<template>
  <div class="inline-flex items-center gap-2">
    <input
      v-bind="$attrs"
      type="number"
      inputmode="decimal"
      step="any"
      :min="minInUnit"
      :value="text"
      :placeholder="placeholder"
      :disabled="disabled"
      :aria-invalid="invalid || textInvalid ? 'true' : undefined"
      class="byte-size-input input-base w-30 disabled:opacity-60 disabled:cursor-not-allowed"
      :class="invalid || textInvalid ? 'ring-admin-danger' : 'hover:ring-admin-muted'"
      @input="onInput"
      @change="onChange"
    >
    <OptionSelect
      :model-value="unit"
      :options="UNIT_OPTIONS"
      :placeholder="t('ui.byteSizeInput.unit')"
      :aria-label="t('ui.byteSizeInput.unit')"
      :clearable="false"
      :disabled="disabled"
      @update:model-value="onUnit"
    />
  </div>
</template>

<style scoped>
.byte-size-input { -moz-appearance: textfield; appearance: textfield; }
.byte-size-input::-webkit-inner-spin-button,
.byte-size-input::-webkit-outer-spin-button { -webkit-appearance: none; margin: 0; }
</style>
