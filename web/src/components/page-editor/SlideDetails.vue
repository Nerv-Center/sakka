<script setup lang="ts">
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'

type Detail = { label: string; value: string }
const props = defineProps<{ details: Detail[] }>()
const emit = defineEmits<{ update: [details: Detail[]] }>()
const { t } = usePageEditorI18n()
function update(index: number, key: keyof Detail, value: string) {
  emit('update', props.details.map((detail, i) => i === index ? { ...detail, [key]: value } : detail))
}
function move(index: number, offset: number) {
  const details = [...props.details]
  details.splice(index + offset, 0, details.splice(index, 1)[0]!)
  emit('update', details)
}
</script>

<template>
  <details :open="details.length > 0" class="slide-details">
    <summary>{{ t('details') }}</summary>
    <div v-for="(detail, index) in details" :key="index" class="detail">
      <div class="actions"><strong>{{ index + 1 }}</strong>
        <button type="button" :aria-label="t('moveUp')" :disabled="index === 0" @click="move(index, -1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button>
        <button type="button" :aria-label="t('moveDown')" :disabled="index === details.length - 1" @click="move(index, 1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
        <button type="button" :aria-label="t('remove')" @click="emit('update', details.filter((_, i) => i !== index))"><span class="i-carbon-trash-can" aria-hidden="true" /></button>
      </div>
      <label>{{ t('label') }}<input :value="detail.label" @input="update(index, 'label', ($event.target as HTMLInputElement).value)"></label>
      <label>{{ t('value') }}<textarea :value="detail.value" rows="2" @input="update(index, 'value', ($event.target as HTMLTextAreaElement).value)" /></label>
    </div>
    <button type="button" :disabled="details.length >= 32" @click="emit('update', [...details, { label: '', value: '' }])">{{ t('addDetail') }}</button>
  </details>
</template>

<style scoped>
.slide-details { margin: 15px 0; font-size: 12px; }
summary { cursor: pointer; padding: 8px 0; }
.detail { border-bottom: 1px solid var(--admin-border); padding: 10px 0; margin-bottom: 10px; }
.actions { display: flex; gap: 6px; align-items: center; }.actions strong { flex: 1; }
label { display: grid; gap: 6px; margin: 10px 0; }
input, textarea { width: 100%; padding: 8px; font: inherit; font-size: 14px; color: var(--admin-fg); background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 5px; }textarea { resize: vertical; }
button { display: inline-flex; align-items: center; justify-content: center; min-height: 36px; min-width: 36px; padding: 6px 9px; background: var(--admin-surface); color: var(--admin-fg); border: 1px solid var(--admin-border); border-radius: 5px; cursor: pointer; }button:disabled { opacity: .45; cursor: default; }
:is(button,input,textarea,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { button { min-width: 44px; min-height: 44px; }input, textarea { font-size: 16px; } }
</style>
