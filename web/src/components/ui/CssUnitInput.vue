<script setup lang="ts">
import { computed, inject, type Ref } from 'vue'

export interface ScreenRef {
  label: string
  width: number
}

const COMMON_SCREENS: ScreenRef[] = [
  { label: 'Mobile', width: 375 },
  { label: 'Tablet', width: 768 },
  { label: '1080p', width: 1920 },
  { label: '1440p', width: 2560 },
]

const props = withDefaults(defineProps<{
  modelValue: number
  unit: string
  label: string
  min: number
  max: number
  step?: number
  /** Current preview area width in px — overrides injected value if set */
  previewWidth?: number
  /** Root font size assumption for rem→px conversion */
  rootFontSize?: number
}>(), {
  step: 1,
  previewWidth: 0,
  rootFontSize: 16,
})

// Use explicit prop if non-zero, otherwise fall back to UiEditor's provided value
const injectedPreviewWidth = inject<Ref<number>>('uiEditorPreviewWidth', null as any)
const resolvedPreviewWidth = computed(() =>
  props.previewWidth || injectedPreviewWidth?.value || 0
)

const emit = defineEmits<{
  'update:modelValue': [value: number]
}>()

/** Convert the current value to an absolute px equivalent */
const pxEquivalent = computed(() => {
  if (props.unit === 'rem') return props.modelValue * props.rootFontSize
  if (props.unit === 'px') return props.modelValue
  // % — can't convert without knowing parent, skip
  return null
})

/** How the value fills common screen widths */
const screenContext = computed(() => {
  const px = pxEquivalent.value
  if (px === null) return []
  return COMMON_SCREENS.map(s => ({
    label: s.label,
    width: s.width,
    percent: Math.round((px / s.width) * 100),
  }))
})

/** How the value fills the current preview area */
const previewFill = computed(() => {
  const px = pxEquivalent.value
  const pw = resolvedPreviewWidth.value
  if (px === null || !pw) return null
  return Math.round((px / pw) * 100)
})

function onSliderInput(e: Event) {
  emit('update:modelValue', +(e.target as HTMLInputElement).value)
}

function onNumberInput(e: Event) {
  const raw = (e.target as HTMLInputElement).value
  const num = parseFloat(raw)
  if (!isNaN(num)) {
    emit('update:modelValue', Math.min(props.max, Math.max(props.min, num)))
  }
}
</script>

<template>
  <div class="css-unit-input">
    <div class="cui-header">
      <label class="cui-label">{{ label }}</label>
      <div class="cui-value-group">
        <input
          type="number"
          class="cui-number"
          :value="modelValue"
          :min="min"
          :max="max"
          :step="step"
          @change="onNumberInput"
        />
        <span class="cui-unit">{{ unit }}</span>
      </div>
    </div>

    <input
      type="range"
      class="cui-slider"
      :value="modelValue"
      :min="min"
      :max="max"
      :step="step"
      @input="onSliderInput"
    />

    <!-- Context bar: px equivalent + screen fill indicators -->
    <div v-if="pxEquivalent !== null" class="cui-context">
      <span class="cui-px">= {{ pxEquivalent }}px</span>
      <span v-if="previewFill !== null" class="cui-preview-fill">
        {{ previewFill }}% of preview
      </span>
      <div class="cui-screens">
        <span
          v-for="s in screenContext"
          :key="s.label"
          class="cui-screen"
          :class="{ 'cui-screen-overflow': s.percent > 100 }"
          :title="`${pxEquivalent}px is ${s.percent}% of ${s.width}px (${s.label})`"
        >
          <span class="cui-screen-bar" :style="{ width: Math.min(s.percent, 100) + '%' }"></span>
          <span class="cui-screen-label">{{ s.label }}</span>
          <span class="cui-screen-pct">{{ s.percent }}%</span>
        </span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.css-unit-input {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.cui-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.cui-label {
  font-size: 0.75rem;
  font-weight: 600;
  color: #374151;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.cui-value-group {
  display: flex;
  align-items: baseline;
  gap: 0.2rem;
}

.cui-number {
  width: 3.5rem;
  padding: 0.2rem 0.35rem;
  font-size: 0.8rem;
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
.cui-number::-webkit-inner-spin-button,
.cui-number::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.cui-number:focus {
  border-color: #a5b4fc;
}

.cui-unit {
  font-size: 0.7rem;
  color: #9ca3af;
  font-weight: 400;
}

.cui-slider {
  width: 100%;
  accent-color: #6366f1;
}

/* ── Context display ── */
.cui-context {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  padding-top: 0.15rem;
}

.cui-px {
  font-size: 0.65rem;
  color: #6b7280;
  font-variant-numeric: tabular-nums;
}

.cui-preview-fill {
  font-size: 0.6rem;
  color: #818cf8;
  font-weight: 500;
}

/* ── Screen reference bars ── */
.cui-screens {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}

.cui-screen {
  display: grid;
  grid-template-columns: 1fr auto auto;
  align-items: center;
  gap: 0.4rem;
  height: 14px;
}

.cui-screen-bar {
  height: 4px;
  border-radius: 2px;
  background: #c7d2fe;
  min-width: 2px;
  transition: width 0.15s ease;
}
.cui-screen-overflow .cui-screen-bar {
  background: #fbbf24;
}

.cui-screen-label {
  font-size: 0.55rem;
  color: #9ca3af;
  width: 2.8rem;
  text-align: right;
}

.cui-screen-pct {
  font-size: 0.55rem;
  color: #6b7280;
  font-variant-numeric: tabular-nums;
  width: 2rem;
  text-align: right;
}
</style>
