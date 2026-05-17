<script setup lang="ts">
import { ref, watch, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { colorToHex } from '@/utils/css-vars'

const props = defineProps<{ modelValue: string }>()
const emit = defineEmits<{ 'update:modelValue': [hex: string] }>()
const { t } = useI18n()

const HEX_RE = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i

const textValue = ref(props.modelValue)
watch(() => props.modelValue, (v) => { textValue.value = v })

const open = ref(false)
const rootRef = ref<HTMLElement | null>(null)

function togglePicker() {
  open.value = !open.value
}

function handlePickerChange(c: string | { hex?: string; hex8?: string }) {
  // vue-color v3 emits a string when given a string, or an object {hex, hex8}
  // when its internal state changes. Normalize to a 6-digit lowercase hex.
  const raw = typeof c === 'string' ? c : (c.hex8?.slice(0, 7) ?? c.hex ?? '')
  if (!raw) return
  const hex = colorToHex(raw).toLowerCase()
  if (HEX_RE.test(hex)) {
    textValue.value = hex
    emit('update:modelValue', hex)
  }
}

function handleTextBlur() {
  if (HEX_RE.test(textValue.value)) {
    emit('update:modelValue', textValue.value.toLowerCase())
  } else {
    textValue.value = props.modelValue
  }
}

function handleTextEnter() {
  handleTextBlur()
}

// Click-outside to close
function onDocMouseDown(e: MouseEvent) {
  if (!open.value) return
  if (rootRef.value && rootRef.value.contains(e.target as Node)) return
  open.value = false
}

watch(open, (v) => {
  if (v) document.addEventListener('mousedown', onDocMouseDown)
  else document.removeEventListener('mousedown', onDocMouseDown)
})

onBeforeUnmount(() => {
  document.removeEventListener('mousedown', onDocMouseDown)
})
</script>

<template>
  <div ref="rootRef" class="color-seed-input">
    <div class="swatch-wrap">
      <button
        type="button"
        class="swatch"
        :style="{ backgroundColor: modelValue }"
        :aria-label="t('admin.theme.seedSwatchLabel')"
        :aria-expanded="open"
        @click="togglePicker"
      ></button>
      <div v-if="open" class="picker-popover" data-color-picker>
        <ChromePicker
          :model-value="modelValue"
          @update:model-value="handlePickerChange"
        />
      </div>
    </div>
    <input
      type="text"
      v-model="textValue"
      class="hex-input"
      :aria-label="t('admin.theme.seedHexLabel')"
      maxlength="7"
      spellcheck="false"
      autocapitalize="off"
      @blur="handleTextBlur"
      @keydown.enter="handleTextEnter"
    />
  </div>
</template>

<style scoped>
.color-seed-input { display: inline-flex; gap: 8px; align-items: center; position: relative; }
.swatch-wrap { position: relative; }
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
.picker-popover {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  z-index: 50;
  border-radius: 8px;
  overflow: hidden;
  /* Elevation: hairline ring + diffuse drop shadow keep the popover
     visually distinct from the modal beneath in both light and dark
     modes, where surface and modal share the same token. */
  box-shadow:
    0 0 0 1px rgba(0, 0, 0, 0.08),
    0 16px 48px -8px rgba(0, 0, 0, 0.4),
    0 4px 16px -4px rgba(0, 0, 0, 0.2);
}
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
