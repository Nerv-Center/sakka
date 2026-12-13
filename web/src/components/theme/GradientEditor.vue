<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

export interface GradientStop {
  color: string
  position: number
}

const props = defineProps<{
  stops: GradientStop[]
  direction: string
  readOnly?: boolean
  /** Saved CSS gradient string — enables reset when current differs */
  originalValue?: string
}>()

const emit = defineEmits<{
  'update:stops': [stops: GradientStop[]]
  'update:direction': [direction: string]
  apply: []
}>()

/** Parse a CSS linear-gradient string into direction + stops */
function parseGradient(css: string): { direction: string; stops: GradientStop[] } | null {
  const match = css.match(/^linear-gradient\((.+)\)$/)
  if (!match) return null
  const inner = match[1]!
  // Split on commas, but the first segment is direction if it doesn't contain #/rgb
  const parts = inner.split(/,\s*/)
  if (parts.length < 2) return null
  // Check if first part is a direction (not a color stop)
  const firstIsDirection = /^(to\s|[\d.]+deg)/.test(parts[0]!.trim())
  const direction = firstIsDirection ? parts[0]!.trim() : 'to bottom'
  const stopParts = firstIsDirection ? parts.slice(1) : parts
  const stops: GradientStop[] = stopParts.map(s => {
    const m = s.trim().match(/^(.+?)\s+([\d.]+)%$/)
    if (m) return { color: m[1]!.trim(), position: parseFloat(m[2]!) }
    return { color: s.trim(), position: 0 }
  })
  // Assign even positions to stops without explicit position
  if (stops.length >= 2 && stops.every(s => s.position === 0)) {
    stops.forEach((s, i) => { s.position = Math.round((i / (stops.length - 1)) * 100) })
  }
  return { direction, stops }
}

const isChanged = computed(() => {
  if (!props.originalValue || props.originalValue === 'none') return false
  return gradientCss.value !== props.originalValue
})

function resetToOriginal() {
  if (!props.originalValue) return
  const parsed = parseGradient(props.originalValue)
  if (parsed) {
    emit('update:direction', parsed.direction)
    emit('update:stops', parsed.stops)
  }
}

const DIRECTIONS = computed(() => [
  { value: 'to bottom', label: t('theme.gradientEditor.dirTopBottom') },
  { value: 'to top', label: t('theme.gradientEditor.dirBottomTop') },
  { value: 'to right', label: t('theme.gradientEditor.dirLeftRight') },
  { value: 'to left', label: t('theme.gradientEditor.dirRightLeft') },
  { value: '135deg', label: t('theme.gradientEditor.dirDiagDown') },
  { value: '45deg', label: t('theme.gradientEditor.dirDiagUp') },
  { value: 'to bottom right', label: t('theme.gradientEditor.dirCornerDown') },
])

const gradientCss = computed(() => {
  const stops = props.stops
    .map(s => `${s.color} ${s.position}%`)
    .join(', ')
  return `linear-gradient(${props.direction}, ${stops})`
})

// The bar always renders left-to-right regardless of actual gradient direction
const barCss = computed(() => {
  const stops = [...props.stops]
    .sort((a, b) => a.position - b.position)
    .map(s => `${s.color} ${s.position}%`)
    .join(', ')
  return `linear-gradient(to right, ${stops})`
})

// --- Drag state ---
const barRef = ref<HTMLElement | null>(null)
const draggingIndex = ref(-1)
const selectedIndex = ref(0)

function getPositionFromEvent(e: MouseEvent): number {
  if (!barRef.value) return 0
  const rect = barRef.value.getBoundingClientRect()
  const x = e.clientX - rect.left
  const pct = (x / rect.width) * 100
  return Math.round(Math.min(100, Math.max(0, pct)))
}

function onStopMouseDown(index: number, e: MouseEvent) {
  if (props.readOnly) return
  e.preventDefault()
  selectedIndex.value = index
  draggingIndex.value = index

  function onMove(e: MouseEvent) {
    const pos = getPositionFromEvent(e)
    const newStops = [...props.stops]
    newStops[draggingIndex.value] = { ...newStops[draggingIndex.value]!, position: pos }
    emit('update:stops', newStops)
  }

  function onUp() {
    draggingIndex.value = -1
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onUp)
  }

  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)
}

function onBarClick(e: MouseEvent) {
  if (props.readOnly) return
  // Only add stop if clicking on the bar itself, not on an existing stop
  const target = e.target as HTMLElement
  if (target.classList.contains('ge-stop')) return
  const pos = getPositionFromEvent(e)
  // Interpolate color at this position from neighboring stops
  const sorted = [...props.stops].sort((a, b) => a.position - b.position)
  let color = sorted[0]?.color ?? '#000000'
  for (let i = 0; i < sorted.length - 1; i++) {
    if (pos >= sorted[i]!.position && pos <= sorted[i + 1]!.position) {
      // Simple: pick the closer stop's color
      const mid = (sorted[i]!.position + sorted[i + 1]!.position) / 2
      color = pos < mid ? sorted[i]!.color : sorted[i + 1]!.color
      break
    }
  }
  const newStops = [...props.stops, { color, position: pos }]
  emit('update:stops', newStops)
  selectedIndex.value = newStops.length - 1
}

function removeStop(index: number) {
  if (props.stops.length <= 2) return
  const newStops = props.stops.filter((_, i) => i !== index)
  emit('update:stops', newStops)
  if (selectedIndex.value >= newStops.length) {
    selectedIndex.value = newStops.length - 1
  }
}

function updateStopColor(index: number, color: string) {
  const newStops = [...props.stops]
  newStops[index] = { ...newStops[index]!, color }
  emit('update:stops', newStops)
}

function updateStopPosition(index: number, position: number) {
  const clamped = Math.min(100, Math.max(0, position))
  const newStops = [...props.stops]
  newStops[index] = { ...newStops[index]!, position: clamped }
  emit('update:stops', newStops)
}
</script>

<template>
  <div class="gradient-editor">
    <!-- Live preview swatch -->
    <div class="ge-preview" :style="{ background: gradientCss }"></div>

    <!-- Draggable gradient bar -->
    <div class="ge-bar-wrap">
      <div ref="barRef" class="ge-bar" :style="{ background: barCss }" @click="onBarClick">
        <button
          v-for="(stop, i) in stops"
          :key="i"
          class="ge-stop"
          :class="{ 'ge-stop-selected': i === selectedIndex, 'ge-stop-dragging': i === draggingIndex }"
          :style="{ left: stop.position + '%', '--stop-color': stop.color }"
          :title="`${stop.color} at ${stop.position}% — double-click to remove`"
          @mousedown="onStopMouseDown(i, $event)"
          @click.stop="selectedIndex = i"
          @dblclick.stop="removeStop(i)"
        ></button>
      </div>
    </div>

    <!-- Selected stop detail -->
    <div v-if="stops[selectedIndex]" class="ge-detail">
      <div class="ge-detail-row">
        <input
          type="color"
          :value="stops[selectedIndex]!.color"
          :disabled="readOnly"
          class="ge-color-input"
          @input="updateStopColor(selectedIndex, ($event.target as HTMLInputElement).value)"
        >
        <input
          type="text"
          :value="stops[selectedIndex]!.color"
          :disabled="readOnly"
          class="ge-hex-input"
          @change="updateStopColor(selectedIndex, ($event.target as HTMLInputElement).value)"
        >
        <input
          type="number"
          :value="stops[selectedIndex]!.position"
          :disabled="readOnly"
          min="0" max="100"
          class="ge-pos-input"
          @change="updateStopPosition(selectedIndex, +($event.target as HTMLInputElement).value)"
        >
        <span class="ge-pos-unit">%</span>
        <button
          v-if="stops.length > 2"
          :disabled="readOnly"
          class="ge-remove"
          :title="t('theme.gradientEditor.removeStop')"
          @click="removeStop(selectedIndex)"
        >
          <div class="i-carbon-close text-xs"></div>
        </button>
      </div>
    </div>

    <!-- Direction -->
    <div class="ge-direction">
      <label class="ge-label">{{ t('theme.gradientEditor.direction') }}</label>
      <select
        :value="direction"
        :disabled="readOnly"
        class="ge-select"
        @change="emit('update:direction', ($event.target as HTMLSelectElement).value)"
      >
        <option v-for="d in DIRECTIONS" :key="d.value" :value="d.value">{{ d.label }}</option>
      </select>
    </div>

    <!-- Actions -->
    <div class="ge-actions">
      <button
        :disabled="readOnly"
        class="ge-apply"
        @click="emit('apply')"
      >{{ t('theme.gradientEditor.apply') }}</button>
      <button
        v-if="isChanged"
        :disabled="readOnly"
        class="ge-reset"
        :title="t('theme.gradientEditor.resetTitle')"
        @click="resetToOriginal"
      >
        <div class="i-carbon-undo text-xs"></div>
        {{ t('theme.gradientEditor.reset') }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.gradient-editor {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.ge-preview {
  height: 2.5rem;
  border-radius: 6px;
  border: 1px solid var(--admin-border);
}

/* ── Gradient bar with draggable stops ── */
.ge-bar-wrap {
  padding: 0.5rem 0;
}

.ge-bar {
  position: relative;
  height: 16px;
  border-radius: 4px;
  border: 1px solid var(--admin-border);
  cursor: crosshair;
}

.ge-stop {
  position: absolute;
  top: 50%;
  width: 14px;
  height: 14px;
  border: 2px solid #fff;
  border-radius: 50%;
  background: var(--stop-color);
  box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.25), 0 1px 3px rgba(0, 0, 0, 0.2);
  transform: translate(-50%, -50%);
  cursor: grab;
  padding: 0;
  z-index: 1;
  transition: box-shadow 0.1s;
}
.ge-stop:hover {
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--admin-accent) 50%, transparent), 0 1px 4px rgba(0, 0, 0, 0.3);
}
.ge-stop-selected {
  box-shadow: 0 0 0 2px var(--admin-accent), 0 1px 4px rgba(0, 0, 0, 0.3);
  z-index: 2;
}
.ge-stop-dragging {
  cursor: grabbing;
  box-shadow: 0 0 0 2px var(--admin-accent), 0 2px 8px rgba(0, 0, 0, 0.3);
}

/* ── Selected stop detail row ── */
.ge-detail {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.ge-detail-row {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}

.ge-color-input {
  width: 24px;
  height: 24px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  padding: 0;
  cursor: pointer;
}

.ge-hex-input {
  flex: 1;
  padding: 0.25rem 0.4rem;
  font-size: 0.7rem;
  font-family: monospace;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
}
.ge-hex-input:focus { border-color: var(--admin-accent); }

.ge-pos-input {
  width: 2.8rem;
  padding: 0.25rem 0.3rem;
  font-size: 0.7rem;
  text-align: center;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
  -moz-appearance: textfield;
}
.ge-pos-input::-webkit-inner-spin-button,
.ge-pos-input::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.ge-pos-input:focus { border-color: var(--admin-accent); }

.ge-pos-unit {
  font-size: 0.6rem;
  color: var(--admin-muted);
}

.ge-remove {
  color: var(--admin-border);
  background: none;
  border: none;
  cursor: pointer;
  padding: 0.15rem;
  border-radius: 3px;
  display: flex;
  align-items: center;
}
.ge-remove:hover { color: var(--admin-danger-text); background: color-mix(in srgb, var(--admin-danger) 12%, var(--admin-surface)); }

/* ── Direction ── */
.ge-direction {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.ge-label {
  font-size: 0.65rem;
  color: var(--admin-muted);
  white-space: nowrap;
}

.ge-select {
  flex: 1;
  padding: 0.25rem 0.4rem;
  font-size: 0.7rem;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
}
.ge-select:focus { border-color: var(--admin-accent); }

/* ── Actions ── */
.ge-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.ge-apply {
  padding: 0.3rem 0.75rem;
  font-size: 0.7rem;
  font-weight: 500;
  border: none;
  border-radius: 4px;
  background: var(--admin-accent);
  color: #fff;
  cursor: pointer;
  transition: filter 0.15s;
}
.ge-apply:hover { filter: brightness(0.9); }
.ge-apply:disabled { opacity: 0.5; cursor: default; }

.ge-reset {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.3rem 0.6rem;
  font-size: 0.65rem;
  color: var(--admin-muted);
  background: none;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  cursor: pointer;
  transition: color 0.15s, border-color 0.15s;
}
.ge-reset:hover { color: var(--admin-accent); border-color: var(--admin-accent); }
</style>
