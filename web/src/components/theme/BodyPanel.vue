<script setup lang="ts">
import { computed, ref } from 'vue'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { classifyValue } from '@/utils/css-vars'

export type ContentLayout = 'full' | 'contained'

const props = defineProps<{
  contentBg: string
  mainBg: string
  wrapBg: string
  contentRadius: string
  /** Resolved --bg color (hex) for fallback display when contentBg is var(--bg) */
  resolvedBg?: string
  readOnly?: boolean
  originalContentBg?: string
}>()

const emit = defineEmits<{
  'update:contentBg': [value: string]
  'update:mainBg': [value: string]
  'update:wrapBg': [value: string]
  'update:contentRadius': [value: string]
}>()

const showPicker = ref(false)

// --- Derived state ---
const isTransparent = computed(() =>
  props.contentBg === 'transparent'
)

const contentLayout = computed<ContentLayout>(() =>
  props.wrapBg !== 'none' ? 'contained' : 'full'
)

const isRounded = computed(() =>
  props.contentRadius !== '0' && props.contentRadius !== '0px'
)

/** Resolve var(--bg) references to actual displayable hex color */
const displayColor = computed(() => {
  const v = props.contentBg
  if (v.startsWith('var(')) return props.resolvedBg ?? '#fafafa'
  return v
})

const isChanged = computed(() =>
  props.originalContentBg != null && props.contentBg !== props.originalContentBg
)

// --- Actions ---
function onPickerChange(c: string | { hex: string; hex8?: string }) {
  const hex = typeof c === 'string' ? c
    : c.hex8 ? c.hex8.slice(0, 7)
    : c.hex
  if (hex && classifyValue(hex) === 'color') {
    emit('update:contentBg', hex)
  }
}

function toggleTransparent() {
  if (isTransparent.value) {
    emit('update:contentBg', props.originalContentBg ?? 'var(--bg)')
  } else {
    emit('update:contentBg', 'transparent')
  }
}

function setLayout(mode: ContentLayout) {
  if (mode === 'full') {
    emit('update:mainBg', 'var(--content-bg)')
    emit('update:wrapBg', 'none')
    emit('update:contentRadius', '0')
  } else {
    emit('update:mainBg', 'none')
    emit('update:wrapBg', 'var(--content-bg)')
  }
}

function toggleRounded() {
  emit('update:contentRadius', isRounded.value ? '0' : 'var(--radius)')
}

function reset() {
  if (props.originalContentBg != null) {
    emit('update:contentBg', props.originalContentBg)
  }
}
</script>

<template>
  <div class="body-panel">
    <!-- Transparent toggle -->
    <div class="bp-field">
      <div class="bp-label-row">
        <label class="bp-label">Show Background Through</label>
        <button
          v-if="isChanged"
          class="bp-reset"
          title="Reset to saved"
          @click="reset"
        >
          <div class="i-carbon-undo text-xs"></div>
        </button>
      </div>
      <p class="bp-hint">
        When on, the content area becomes transparent so the page
        background (gradient, image, or effect) shows through.
      </p>
      <label class="bp-toggle">
        <input
          type="checkbox"
          :checked="isTransparent"
          :disabled="readOnly"
          class="accent-indigo-500"
          @change="toggleTransparent"
        >
        <span>{{ isTransparent ? 'Transparent' : 'Opaque' }}</span>
      </label>
    </div>

    <!-- Content layout mode (only when opaque) -->
    <div v-if="!isTransparent" class="bp-field">
      <label class="bp-label">Content Width</label>
      <p class="bp-hint">
        Full stretches edge-to-edge. Contained matches the content column width.
      </p>
      <div class="bp-segmented">
        <button
          class="bp-seg-btn"
          :class="{ 'bp-seg-active': contentLayout === 'full' }"
          :disabled="readOnly"
          @click="setLayout('full')"
        >Full</button>
        <button
          class="bp-seg-btn"
          :class="{ 'bp-seg-active': contentLayout === 'contained' }"
          :disabled="readOnly"
          @click="setLayout('contained')"
        >Contained</button>
      </div>
    </div>

    <!-- Rounded edges (only when contained) -->
    <div v-if="!isTransparent && contentLayout === 'contained'" class="bp-field">
      <label class="bp-toggle">
        <input
          type="checkbox"
          :checked="isRounded"
          :disabled="readOnly"
          class="accent-indigo-500"
          @change="toggleRounded"
        >
        <span>Rounded edges</span>
      </label>
    </div>

    <!-- Color picker (only when opaque) -->
    <div v-if="!isTransparent" class="bp-field">
      <label class="bp-label">Content Background</label>
      <div class="flex items-center gap-2">
        <button
          class="bp-swatch"
          :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
          :style="{ backgroundColor: displayColor }"
          @click="showPicker = !showPicker"
        ></button>
        <input
          type="text"
          :value="displayColor"
          :disabled="readOnly"
          class="bp-hex"
          @change="emit('update:contentBg', ($event.target as HTMLInputElement).value)"
        >
      </div>
      <div v-if="showPicker && !readOnly" class="mt-2">
        <ChromePicker
          :model-value="displayColor"
          @update:model-value="onPickerChange"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.body-panel {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.bp-field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.bp-label-row {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}

.bp-label {
  font-size: 0.7rem;
  font-weight: 600;
  color: #374151;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.bp-hint {
  font-size: 0.6rem;
  color: #9ca3af;
  line-height: 1.4;
  margin-bottom: 0.15rem;
}

.bp-toggle {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.75rem;
  color: #374151;
  cursor: pointer;
}

.bp-segmented {
  display: flex;
  border: 1px solid #e5e7eb;
  border-radius: 6px;
  overflow: hidden;
}

.bp-seg-btn {
  flex: 1;
  padding: 0.4rem 0.5rem;
  font-size: 0.7rem;
  border: none;
  cursor: pointer;
  transition: all 0.15s;
  background: #fff;
  color: #9ca3af;
}
.bp-seg-btn:hover { background: #f9fafb; color: #6b7280; }
.bp-seg-active {
  background: #eef2ff;
  color: #6366f1;
  font-weight: 500;
}

.bp-swatch {
  width: 2rem;
  height: 2rem;
  border-radius: 6px;
  border: 1px solid #d1d5db;
  padding: 0;
  shrink: 0;
}

.bp-hex {
  width: 6rem;
  padding: 0.3rem 0.5rem;
  font-size: 0.7rem;
  font-family: monospace;
  border: 1px solid #d1d5db;
  border-radius: 4px;
  outline: none;
  background: #fff;
}
.bp-hex:focus { border-color: #a5b4fc; }
.bp-hex:disabled { background: #f9fafb; color: #9ca3af; }

.bp-reset {
  color: #d1d5db;
  background: none;
  border: none;
  cursor: pointer;
  padding: 0.15rem;
  border-radius: 3px;
  display: flex;
  align-items: center;
}
.bp-reset:hover { color: #6366f1; }
</style>
