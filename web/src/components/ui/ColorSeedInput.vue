<script setup lang="ts">
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { usePopover } from 'mood-web/vue'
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

const pickerDirty = ref(false)
const swatchRef = ref<HTMLButtonElement | null>(null)
const popoverRef = ref<HTMLElement | null>(null)
// The picker mounts at the first open and stays, so it fades out with the panel.
const pickerShown = ref(false)

// The swatch opens and closes the picker; placement, Escape and a press
// outside are mood-web's.
const { controller } = usePopover(popoverRef, swatchRef, {
  onToggle: (open) => { if (!open) finishPicker() },
})

function showPicker(event: ToggleEvent) {
  if (event.newState === 'open') pickerShown.value = true
}

// While the picker is open, Escape belongs to it: the browser closes it (the
// key is not prevented), and a row around it, such as SettingRow cancelling
// an override, does not see the key. Focus usually stays on the swatch, since
// dragging in the picker does not move it, so this sits on the root. The
// live state: the close is reported only one task later.
function keepEscape(event: KeyboardEvent) {
  if (controller.value?.isOpen) event.stopPropagation()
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

/** Emits the picked color once, when the picker closes. */
function finishPicker() {
  if (pickerDirty.value) emit('change', textValue.value)
  pickerDirty.value = false
}
</script>

<template>
  <div class="color-seed-input" @keydown.esc="keepEscape">
    <button
      ref="swatchRef"
      type="button"
      class="swatch"
      :style="{ backgroundColor: modelValue }"
      :aria-label="label ? t('admin.theme.colorPickerLabel', { label }) : t('admin.theme.seedSwatchLabel')"
      :aria-describedby="ariaDescribedby"
      :aria-busy="ariaBusy"
      :aria-invalid="ariaInvalid"
      :disabled="disabled"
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
    <div
      ref="popoverRef"
      class="picker-popover"
      data-color-picker
      @beforetoggle="showPicker"
    >
      <ChromePicker
        v-if="pickerShown"
        :model-value="modelValue"
        @update:model-value="handlePickerChange"
      />
    </div>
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
/* The picker draws its own surface; no padding, border or background around it. */
.picker-popover {
  padding: 0;
  border: 0;
  background: transparent;
  border-radius: 8px;
  overflow: hidden;
  box-shadow:
    0 0 0 1px rgba(0, 0, 0, 0.08),
    0 16px 48px -8px rgba(0, 0, 0, 0.4),
    0 4px 16px -4px rgba(0, 0, 0, 0.2);
}
</style>
