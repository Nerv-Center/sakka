<script setup lang="ts">
import { computed, ref, watch, useAttrs, useId } from 'vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
defineOptions({ inheritAttrs: false })
const controlAttrs = useAttrs()

export interface ReferencePoint {
  label: string
  /** The reference value to compare against (in the same unit as the slider) */
  value: number
}

const props = withDefaults(defineProps<{
  modelValue: number
  min: number
  max: number
  step?: number
  label?: string
  /** Unit suffix displayed next to the number input (%, px, deg, x, rem, ms, etc.) */
  unit?: string
  /** Reset target value. Reset button appears when modelValue differs from this. */
  defaultValue?: number
  /** Ruler marks with clickable labels. Visual only, no sticky behavior. */
  snaps?: number[]
  /** Named reference values for context bars. */
  references?: ReferencePoint[]
  /**
   * Convert the model value to the unit used by references.
   * E.g. for rem→px: `(v) => v * 16`. Defaults to identity.
   */
  toPx?: (v: number) => number
  /** Compact variant for tight spaces (smaller labels/inputs). */
  compact?: boolean
  /** Disabled state. */
  disabled?: boolean
  /** Formatted message for a number outside min..max; replaces the shared one. */
  rangeError?: string
  /** Formatted message for a number off the step; replaces the shared one. */
  stepError?: string
}>(), {
  step: 1,
  label: '',
  unit: '',
  defaultValue: undefined,
  snaps: () => [],
  references: () => [],
  toPx: undefined,
  compact: false,
  disabled: false,
  rangeError: undefined,
  stepError: undefined,
})

const emit = defineEmits<{
  'update:modelValue': [value: number]
  'change': [value: number]
  'validity-change': [valid: boolean]
}>()

const inputId = useId()
const errorId = useId()
const numberDraft = ref(String(props.modelValue))
const showError = ref(false)
const describedBy = computed(() => showError.value && numberError.value ? errorId : String(controlAttrs['aria-describedby'] ?? '') || undefined)
const numberError = computed(() => {
  const value = Number(numberDraft.value)
  if (!numberDraft.value.trim() || !Number.isFinite(value) || value < props.min || value > props.max) {
    return props.rangeError ?? t('ui.rangeSlider.rangeError', { min: props.min, max: props.max, unit: props.unit })
  }
  const steps = (value - props.min) / props.step
  return Math.abs(steps - Math.round(steps)) > 1e-7
    ? props.stepError ?? t('ui.rangeSlider.stepError', { step: props.step, unit: props.unit }) : ''
})
function clearNumberDraft(value: number) {
  numberDraft.value = String(value)
  showError.value = false
  emit('validity-change', true)
}
watch(() => props.modelValue, clearNumberDraft)
function _onNumberDraft(e: Event) {
  numberDraft.value = (e.target as HTMLInputElement).value
  // Block a parent save immediately, including keyboard shortcuts before blur.
  emit('validity-change', !numberError.value)
}

// --- Reset logic ---
const isChanged = computed(() =>
  props.defaultValue !== undefined && props.modelValue !== props.defaultValue
)

function reset() {
  if (props.defaultValue !== undefined) {
    clearNumberDraft(props.defaultValue)
    emit('update:modelValue', props.defaultValue)
    emit('change', props.defaultValue)
  }
}

// --- Snap mark positions (visual only, no sticky behavior) ---
function snapPosition(snap: number): string {
  const range = props.max - props.min
  if (range === 0) return '0%'
  return `${((snap - props.min) / range) * 100}%`
}

// --- Input handlers ---
function onSliderInput(e: Event) {
  clearNumberDraft(+(e.target as HTMLInputElement).value)
  emit('update:modelValue', +(e.target as HTMLInputElement).value)
}

function onSliderChange(e: Event) {
  emit('change', Number((e.target as HTMLInputElement).value))
}

function onNumberInput(e: Event) {
  _onNumberDraft(e)
  showError.value = true
  if (numberError.value) return
  emit('update:modelValue', Number(numberDraft.value))
  emit('change', Number(numberDraft.value))
}

function jumpToSnap(snap: number) {
  if (!props.disabled) {
    clearNumberDraft(snap)
    emit('update:modelValue', snap)
    emit('change', snap)
  }
}

// --- Reference bars ---
const resolvedPx = computed(() => {
  if (props.toPx) return props.toPx(props.modelValue)
  return props.modelValue
})

const refBars = computed(() => {
  if (props.references.length === 0) return []
  const px = resolvedPx.value
  return props.references.map(r => ({
    label: r.label,
    value: r.value,
    percent: Math.round((px / r.value) * 100),
    overflow: px > r.value,
  }))
})
</script>

<template>
  <div
    class="rs"
    :class="{
      'rs-compact': compact,
      'rs-disabled': disabled,
    }"
  >
    <!-- Header: label + number input + unit + reset -->
    <div v-if="label || unit" class="rs-header">
      <label v-if="label" :for="inputId" class="rs-label">{{ label }}</label>
      <span class="rs-spacer"></span>
      <div class="rs-value-group">
        <input
          type="number"
          class="rs-number"
          :id="inputId"
          :value="numberDraft"
          :min="min"
          :max="max"
          :step="step"
          :disabled="disabled"
          v-bind="controlAttrs"
          :aria-invalid="showError && !!numberError || undefined"
          :aria-describedby="describedBy"
          @input="_onNumberDraft"
          @change="onNumberInput"
        />
        <span v-if="unit" class="rs-unit">{{ unit }}</span>
      </div>
      <button
        v-if="defaultValue !== undefined"
        class="rs-reset"
        :class="isChanged ? 'rs-reset-visible' : 'rs-reset-hidden'"
        :title="t('ui.rangeSlider.resetToDefault')"
        :disabled="disabled"
        @click="reset"
      >&#8634;</button>
    </div>

    <p v-if="showError && numberError" :id="errorId" class="rs-error" role="alert">{{ numberError }}</p>

    <!-- Slider track with snap marks -->
    <div class="rs-track-wrap">
      <input
        type="range"
        class="rs-slider"
        :value="modelValue"
        :min="min"
        :max="max"
        :step="step"
        :disabled="disabled"
        v-bind="controlAttrs"
        @input="onSliderInput"
        @change="onSliderChange"
      />
      <!-- Snap mark indicators on the track -->
      <div v-if="snaps.length > 0" class="rs-marks">
        <span
          v-for="snap in snaps"
          :key="snap"
          class="rs-mark"
          :style="{ left: snapPosition(snap) }"
        ></span>
      </div>
    </div>

    <!-- Snap labels (clickable) -->
    <div v-if="snaps.length > 0" class="rs-snaps">
      <span
        v-for="snap in snaps"
        :key="snap"
        class="rs-snap-label"
        :style="{ left: snapPosition(snap) }"
        @click="jumpToSnap(snap)"
      >{{ snap }}</span>
    </div>

    <!-- Reference context bars -->
    <div v-if="refBars.length > 0" class="rs-refs">
      <div
        v-for="r in refBars"
        :key="r.label"
        class="rs-ref"
        :class="{ 'rs-ref-overflow': r.overflow }"
        :title="`${resolvedPx} is ${r.percent}% of ${r.value} (${r.label})`"
      >
        <span class="rs-ref-bar" :style="{ width: Math.min(r.percent, 100) + '%' }"></span>
        <span class="rs-ref-label">{{ r.label }}</span>
        <span class="rs-ref-pct">{{ r.percent }}%</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.rs-error { margin: 0; color: var(--admin-danger, #dc2626); font-size: .75rem; }
.rs-number[aria-invalid="true"] { border-color: var(--admin-danger, #dc2626); }
.rs {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

/* ── Header ── */
.rs-header {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}
.rs-label {
  font-size: 0.65rem;
  font-weight: 600;
  color: var(--admin-fg);
  text-transform: uppercase;
  letter-spacing: 0.04em;
  flex-shrink: 0;
}
.rs-spacer { flex: 1; }

.rs-value-group {
  display: flex;
  align-items: baseline;
  gap: 0.15rem;
}
.rs-number {
  width: 3.2rem;
  padding: 0.15rem 0.3rem;
  font-size: 0.75rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  text-align: right;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
  color: var(--admin-fg);
  -moz-appearance: textfield;
}
.rs-number::-webkit-inner-spin-button,
.rs-number::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.rs-number:focus { border-color: var(--admin-accent); }

.rs-unit {
  font-size: 0.6rem;
  color: var(--admin-muted);
  font-weight: 400;
  min-width: 0.8rem;
}

/* ── Reset button ── */
.rs-reset {
  width: 18px; height: 18px;
  border: none; background: none; cursor: pointer;
  color: var(--admin-border); border-radius: 3px;
  display: flex; align-items: center; justify-content: center;
  font-size: 0.7rem; transition: all 0.1s;
  flex-shrink: 0; padding: 0;
}
.rs-reset:hover { color: var(--admin-accent-text); background: var(--admin-accent-soft); }
.rs-reset-visible { color: var(--admin-accent); }
.rs-reset-hidden { visibility: hidden; }

/* ── Slider track ── */
.rs-track-wrap {
  position: relative;
  height: 20px;
  display: flex;
  align-items: center;
}
.rs-slider {
  width: 100%;
  height: 4px;
  -webkit-appearance: none;
  appearance: none;
  background: var(--admin-border);
  border-radius: 2px;
  outline: none;
  position: relative;
  z-index: 1;
  accent-color: var(--admin-accent);
}
/* The admin focus ring, 5px out so it clears the 14px thumb on the 4px track. */
.rs-slider:focus-visible { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: 5px; }
.rs-slider::-webkit-slider-thumb {
  -webkit-appearance: none;
  width: 14px; height: 14px;
  background: var(--admin-accent); border-radius: 50%; cursor: pointer;
  border: 2px solid #fff;
  box-shadow: 0 1px 3px rgba(0,0,0,0.15);
}

/* ── Snap marks ── */
.rs-marks {
  position: absolute;
  inset: 0;
  pointer-events: none;
  /* padding to align with slider thumb center */
  padding: 0 7px;
}
.rs-mark {
  position: absolute;
  width: 2px;
  height: 8px;
  background: var(--admin-border);
  border-radius: 1px;
  top: 50%;
  transform: translate(-50%, -50%);
}

/* ── Snap labels ── */
.rs-snaps {
  position: relative;
  height: 12px;
  padding: 0 7px;
}
.rs-snap-label {
  position: absolute;
  font-size: 0.5rem;
  color: var(--admin-accent);
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  transform: translateX(-50%);
  transition: color 0.1s;
}
.rs-snap-label:hover { color: var(--admin-accent); filter: brightness(0.8); }

/* ── Reference bars ── */
.rs-refs {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding-top: 0.1rem;
}
.rs-ref {
  display: grid;
  grid-template-columns: 1fr auto auto;
  align-items: center;
  gap: 0.4rem;
  height: 14px;
}
.rs-ref-bar {
  height: 4px;
  border-radius: 2px;
  background: var(--admin-accent-soft);
  min-width: 2px;
  transition: width 0.15s ease;
}
.rs-ref-overflow .rs-ref-bar { background: #fbbf24; }
.rs-ref-label {
  font-size: 0.55rem;
  color: var(--admin-muted);
  width: 3.5rem;
  text-align: right;
}
.rs-ref-pct {
  font-size: 0.55rem;
  color: var(--admin-muted);
  font-variant-numeric: tabular-nums;
  width: 2rem;
  text-align: right;
}

/* ── Compact variant ── */
.rs-compact .rs-header { gap: 0.25rem; }
.rs-compact .rs-label { font-size: 0.6rem; }
.rs-compact .rs-number { width: 2.5rem; font-size: 0.7rem; padding: 0.1rem 0.2rem; }

/* ── Disabled state ── */
.rs-disabled .rs-label { color: var(--admin-muted); }
.rs-disabled .rs-number {
  background: var(--admin-bg); color: var(--admin-muted); border-color: var(--admin-border);
}
.rs-disabled .rs-slider { opacity: 0.4; pointer-events: none; }
.rs-disabled .rs-reset { display: none; }
.rs-disabled .rs-snap-label { pointer-events: none; }
</style>
