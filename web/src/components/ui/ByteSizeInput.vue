<script setup lang="ts">
/**
 * A size in bytes typed as a number with an MB or GB unit. `null` or 0
 * reads as no limit and shows an empty input with the placeholder.
 *
 * The value is emitted on change (Enter or blur) and when the unit
 * changes, not on every keystroke, so a caller that saves each emitted
 * value saves once per edit. A cleared input emits `null`; text the
 * browser cannot read as a number emits nothing.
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

const emit = defineEmits<{ 'update:modelValue': [value: number | null] }>()
const { t } = useI18n()

const isSet = (bytes: number | null): bytes is number => bytes !== null && bytes > 0
const unitFor = (bytes: number | null): Unit => {
  if (!isSet(bytes)) return props.emptyUnit
  return bytes % UNIT_BYTES.GB === 0 ? 'GB' : 'MB'
}
const textFor = (bytes: number | null, u: Unit) => (isSet(bytes) ? String(Number((bytes / UNIT_BYTES[u]).toFixed(2))) : '')

const unit = ref<Unit>(unitFor(props.modelValue))
const text = ref(textFor(props.modelValue, unit.value))

watch(() => props.modelValue, (bytes) => {
  // An unset value keeps the unit picked for the next number.
  if (isSet(bytes)) unit.value = unitFor(bytes)
  text.value = textFor(bytes, unit.value)
})

const minInUnit = computed(() => props.min / UNIT_BYTES[unit.value])

/** The typed number in bytes, `null` for an empty input, `undefined` for
 *  text that is not a number. */
function typedBytes(raw: string, u: Unit): number | null | undefined {
  const trimmed = raw.trim()
  if (trimmed === '') return null
  const n = Number(trimmed)
  if (!Number.isFinite(n) || n < 0) return undefined
  return Math.round(n * UNIT_BYTES[u])
}

function onInput(e: Event) {
  text.value = (e.target as HTMLInputElement).value
}

function onChange(e: Event) {
  if (props.disabled) return
  const input = e.target as HTMLInputElement
  if (input.validity?.badInput) return
  const bytes = typedBytes(input.value, unit.value)
  if (bytes !== undefined) emit('update:modelValue', bytes)
}

function onUnit(next: string) {
  if (props.disabled || (next !== 'MB' && next !== 'GB') || next === unit.value) return
  unit.value = next
  const bytes = typedBytes(text.value, next)
  if (typeof bytes === 'number') emit('update:modelValue', bytes)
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
      :aria-invalid="invalid ? 'true' : undefined"
      class="byte-size-input input-base w-30 disabled:opacity-60 disabled:cursor-not-allowed"
      :class="invalid ? 'ring-admin-danger' : 'hover:ring-admin-muted'"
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
