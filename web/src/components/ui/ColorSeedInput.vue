<script setup lang="ts">
import { ref, watch, onBeforeUnmount, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '@/utils/css-vars'

const props = withDefaults(defineProps<{
  modelValue: string
  disabled?: boolean
  /** Keep typed text that is not a hex color and emit it as `change`, so the
   *  caller's save can refuse it with a message. Without this the text goes
   *  back to `modelValue`. An emptied field always goes back. */
  emitInvalid?: boolean
  /** An emptied field emits an empty color instead of going back. */
  clearable?: boolean
  /** Longest text the field accepts; raise it for callers that take color names. */
  maxlength?: number
  /** What the color is for; names the text field and the swatch. Without it
   *  they are named for the theme seed color. */
  label?: string
  ariaDescribedby?: string
  ariaBusy?: 'true' | 'false'
  ariaInvalid?: 'true' | 'false'
}>(), { disabled: false, emitInvalid: false, clearable: false, maxlength: 7 })
const emit = defineEmits<{
  'update:modelValue': [hex: string]
  change: [hex: string]
}>()
const { t } = useI18n()

const HEX_RE = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i

const textValue = ref(props.modelValue)
watch(() => props.modelValue, (v) => { textValue.value = v })

const open = ref(false)
const pickerDirty = ref(false)
const rootRef = ref<HTMLElement | null>(null)
const swatchRef = ref<HTMLButtonElement | null>(null)
const popoverRef = ref<HTMLElement | null>(null)

const popoverStyle = ref<Record<string, string>>({})

function computePopoverPosition() {
  const swatch = swatchRef.value
  if (!swatch) return
  const rect = swatch.getBoundingClientRect()
  // ChromePicker default is ~225px wide; assume ~280px tall to be safe.
  const PICKER_W = 240
  const PICKER_H = 300
  const gap = 6
  const vw = window.innerWidth
  const vh = window.innerHeight

  // Default: below the swatch, left-aligned with it.
  let top = rect.bottom + gap
  let left = rect.left

  // Flip above if not enough room below.
  if (top + PICKER_H > vh - 8 && rect.top - gap - PICKER_H > 8) {
    top = rect.top - gap - PICKER_H
  }
  // Nudge left so it stays in the viewport.
  if (left + PICKER_W > vw - 8) left = Math.max(8, vw - PICKER_W - 8)
  if (left < 8) left = 8

  popoverStyle.value = {
    top: `${top}px`,
    left: `${left}px`,
  }
}

async function togglePicker() {
  if (props.disabled) return
  if (open.value) {
    finishPicker()
    return
  }
  open.value = true
  if (open.value) {
    await nextTick()
    computePopoverPosition()
  }
}

function handlePickerChange(c: string | { hex?: string; hex8?: string }) {
  if (props.disabled) return
  const raw = typeof c === 'string' ? c : (c.hex8?.slice(0, 7) ?? c.hex ?? '')
  if (!raw) return
  const hex = colorToHex(raw).toLowerCase()
  if (HEX_RE.test(hex)) {
    textValue.value = hex
    pickerDirty.value = true
    emit('update:modelValue', hex)
  }
}

function handleTextBlur() {
  if (props.clearable && textValue.value.trim() === '') {
    textValue.value = ''
    if (props.modelValue !== '') {
      emit('update:modelValue', '')
      emit('change', '')
    }
  } else if (HEX_RE.test(textValue.value)) {
    const value = textValue.value.toLowerCase()
    emit('update:modelValue', value)
    emit('change', value)
  } else if (props.emitInvalid && textValue.value.trim() !== '' && textValue.value !== props.modelValue) {
    emit('change', textValue.value)
  } else {
    textValue.value = props.modelValue
  }
}

function handleTextEnter() {
  handleTextBlur()
}

function onDocMouseDown(e: MouseEvent) {
  if (!open.value) return
  const target = e.target as Node
  if (rootRef.value?.contains(target)) return
  if (popoverRef.value?.contains(target)) return
  finishPicker()
}

function finishPicker() {
  if (!open.value) return
  open.value = false
  if (pickerDirty.value) emit('change', textValue.value)
  pickerDirty.value = false
}

function onWinChange() {
  if (open.value) computePopoverPosition()
}

watch(open, (v) => {
  if (v) {
    document.addEventListener('mousedown', onDocMouseDown)
    window.addEventListener('resize', onWinChange)
    window.addEventListener('scroll', onWinChange, true)
  } else {
    document.removeEventListener('mousedown', onDocMouseDown)
    window.removeEventListener('resize', onWinChange)
    window.removeEventListener('scroll', onWinChange, true)
  }
})

onBeforeUnmount(() => {
  document.removeEventListener('mousedown', onDocMouseDown)
  window.removeEventListener('resize', onWinChange)
  window.removeEventListener('scroll', onWinChange, true)
})
</script>

<template>
  <div ref="rootRef" class="color-seed-input">
    <button
      ref="swatchRef"
      type="button"
      class="swatch"
      :style="{ backgroundColor: modelValue }"
      :aria-label="label ? t('admin.theme.colorPickerLabel', { label }) : t('admin.theme.seedSwatchLabel')"
      :aria-expanded="open"
      :aria-describedby="ariaDescribedby"
      :aria-busy="ariaBusy"
      :aria-invalid="ariaInvalid"
      :disabled="disabled"
      @click="togglePicker"
    ></button>
    <input
      type="text"
      v-model="textValue"
      class="hex-input"
      :aria-label="label ?? t('admin.theme.seedHexLabel')"
      :maxlength="maxlength"
      spellcheck="false"
      autocapitalize="off"
      :aria-describedby="ariaDescribedby"
      :aria-busy="ariaBusy"
      :aria-invalid="ariaInvalid"
      :disabled="disabled"
      @blur="handleTextBlur"
      @keydown.enter="handleTextEnter"
    />
    <Teleport to="body">
      <div
        v-if="open"
        ref="popoverRef"
        class="picker-popover"
        data-color-picker
        :style="popoverStyle"
      >
        <ChromePicker
          :model-value="modelValue"
          @update:model-value="handlePickerChange"
        />
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.color-seed-input { display: inline-flex; gap: 8px; align-items: center; position: relative; }
.swatch {
  width: 36px; height: 36px;
  padding: 0;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  cursor: pointer;
  background-clip: padding-box;
  transition: border-color 0.12s, box-shadow 0.12s;
}
.swatch:hover { border-color: var(--admin-accent); }
.swatch:focus-visible { outline: none; box-shadow: 0 0 0 2px var(--admin-accent-soft), 0 0 0 3px var(--admin-accent); }
.hex-input {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 12px;
  padding: 6px 8px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  width: 90px;
  text-transform: lowercase;
  background: var(--admin-surface);
  color: var(--admin-fg);
}
.hex-input:focus { border-color: var(--admin-accent); }
</style>

<style>
/* Teleported to body — must NOT be scoped. */
.picker-popover {
  position: fixed;
  z-index: 1000;
  border-radius: 8px;
  overflow: hidden;
  box-shadow:
    0 0 0 1px rgba(0, 0, 0, 0.08),
    0 16px 48px -8px rgba(0, 0, 0, 0.4),
    0 4px 16px -4px rgba(0, 0, 0, 0.2);
}
</style>
