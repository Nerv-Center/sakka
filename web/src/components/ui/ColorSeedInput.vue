<script setup lang="ts">
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{ modelValue: string }>()
const emit = defineEmits<{ 'update:modelValue': [hex: string] }>()
const { t } = useI18n()

const HEX_RE = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i

const textValue = ref(props.modelValue)
watch(() => props.modelValue, (v) => { textValue.value = v })

function handleColorInput(e: Event) {
  const v = (e.target as HTMLInputElement).value
  textValue.value = v
  emit('update:modelValue', v)
}

function handleTextBlur() {
  if (HEX_RE.test(textValue.value)) {
    emit('update:modelValue', textValue.value)
  } else {
    // Revert to current modelValue on invalid input
    textValue.value = props.modelValue
  }
}

function handleTextEnter() {
  handleTextBlur()
}
</script>

<template>
  <div class="color-seed-input">
    <input
      type="color"
      :value="modelValue"
      class="swatch"
      :aria-label="t('admin.theme.seedSwatchLabel')"
      @input="handleColorInput"
    />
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
.color-seed-input { display: inline-flex; gap: 8px; align-items: center; }
.swatch {
  width: 36px; height: 36px;
  padding: 0;
  border: 1px solid #d4dbe8;
  border-radius: 4px;
  cursor: pointer;
}
.swatch::-webkit-color-swatch-wrapper { padding: 2px; }
.swatch::-webkit-color-swatch { border: none; border-radius: 2px; }
.hex-input {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 12px;
  padding: 6px 8px;
  border: 1px solid #d4dbe8;
  border-radius: 4px;
  outline: none;
  width: 90px;
  text-transform: lowercase;
}
.hex-input:focus { border-color: #1e3d6f; }
</style>
