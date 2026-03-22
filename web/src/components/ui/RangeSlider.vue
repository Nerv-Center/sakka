<script setup lang="ts">
import { computed } from 'vue'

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
  /** Sticky detent values. Slider catches at these points; labels are clickable. */
  snaps?: number[]
  /** How many step units away from a snap point still triggers snapping. */
  snapThreshold?: number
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
}>(), {
  step: 1,
  label: '',
  unit: '',
  defaultValue: undefined,
  snaps: () => [],
  snapThreshold: 3,
  references: () => [],
  toPx: undefined,
  compact: false,
  disabled: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: number]
}>()

// --- Reset logic ---
const isChanged = computed(() =>
  props.defaultValue !== undefined && props.modelValue !== props.defaultValue
)

function reset() {
  if (props.defaultValue !== undefined) {
    emit('update:modelValue', props.defaultValue)
  }
}

// --- Snap logic ---
function applySnap(raw: number): number {
  if (props.snaps.length === 0) return raw
  const threshold = props.snapThreshold * props.step
  for (const snap of props.snaps) {
    if (Math.abs(raw - snap) <= threshold) return snap
  }
  return raw
}

function snapPosition(snap: number): string {
  const range = props.max - props.min
  if (range === 0) return '0%'
  return `${((snap - props.min) / range) * 100}%`
}

// --- Input handlers ---
function onSliderInput(e: Event) {
  const raw = +(e.target as HTMLInputElement).value
  emit('update:modelValue', applySnap(raw))
}

function onNumberInput(e: Event) {
  const raw = (e.target as HTMLInputElement).value
  const num = parseFloat(raw)
  if (!isNaN(num)) {
    // Number input bypasses snapping for precise entry
    emit('update:modelValue', Math.min(props.max, Math.max(props.min, num)))
  }
}

function jumpToSnap(snap: number) {
  if (!props.disabled) {
    emit('update:modelValue', snap)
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
      <label v-if="label" class="rs-label">{{ label }}</label>
      <span class="rs-spacer"></span>
      <div class="rs-value-group">
        <input
          type="number"
          class="rs-number"
          :value="modelValue"
          :min="min"
          :max="max"
          :step="step"
          :disabled="disabled"
          @change="onNumberInput"
        />
        <span v-if="unit" class="rs-unit">{{ unit }}</span>
      </div>
      <button
        v-if="defaultValue !== undefined"
        class="rs-reset"
        :class="isChanged ? 'rs-reset-visible' : 'rs-reset-hidden'"
        title="Reset to default"
        :disabled="disabled"
        @click="reset"
      >&#8634;</button>
    </div>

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
        @input="onSliderInput"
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
  color: #374151;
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
  border: 1px solid #e5e7eb;
  border-radius: 4px;
  outline: none;
  background: #fff;
  color: #1f2937;
  -moz-appearance: textfield;
}
.rs-number::-webkit-inner-spin-button,
.rs-number::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.rs-number:focus { border-color: #a5b4fc; }

.rs-unit {
  font-size: 0.6rem;
  color: #9ca3af;
  font-weight: 400;
  min-width: 0.8rem;
}

/* ── Reset button ── */
.rs-reset {
  width: 18px; height: 18px;
  border: none; background: none; cursor: pointer;
  color: #d1d5db; border-radius: 3px;
  display: flex; align-items: center; justify-content: center;
  font-size: 0.7rem; transition: all 0.1s;
  flex-shrink: 0; padding: 0;
}
.rs-reset:hover { color: #6366f1; background: #f5f3ff; }
.rs-reset-visible { color: #a5b4fc; }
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
  background: #e5e7eb;
  border-radius: 2px;
  outline: none;
  position: relative;
  z-index: 1;
  accent-color: #6366f1;
}
.rs-slider::-webkit-slider-thumb {
  -webkit-appearance: none;
  width: 14px; height: 14px;
  background: #6366f1; border-radius: 50%; cursor: pointer;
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
  background: #d1d5db;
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
  color: #c7d2fe;
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  transform: translateX(-50%);
  transition: color 0.1s;
}
.rs-snap-label:hover { color: #6366f1; }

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
  background: #c7d2fe;
  min-width: 2px;
  transition: width 0.15s ease;
}
.rs-ref-overflow .rs-ref-bar { background: #fbbf24; }
.rs-ref-label {
  font-size: 0.55rem;
  color: #9ca3af;
  width: 3.5rem;
  text-align: right;
}
.rs-ref-pct {
  font-size: 0.55rem;
  color: #6b7280;
  font-variant-numeric: tabular-nums;
  width: 2rem;
  text-align: right;
}

/* ── Compact variant ── */
.rs-compact .rs-header { gap: 0.25rem; }
.rs-compact .rs-label { font-size: 0.6rem; }
.rs-compact .rs-number { width: 2.5rem; font-size: 0.7rem; padding: 0.1rem 0.2rem; }

/* ── Disabled state ── */
.rs-disabled .rs-label { color: #9ca3af; }
.rs-disabled .rs-number {
  background: #f9fafb; color: #9ca3af; border-color: #f3f4f6;
}
.rs-disabled .rs-slider { opacity: 0.4; pointer-events: none; }
.rs-disabled .rs-reset { display: none; }
.rs-disabled .rs-snap-label { pointer-events: none; }
</style>
