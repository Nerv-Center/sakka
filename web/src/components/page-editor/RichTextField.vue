<script setup lang="ts">
import { computed, defineAsyncComponent, onErrorCaptured, ref } from 'vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import { readRichText } from './rich-text'
import type { TextLinks } from './rich-text-links'

const RichTextModal = defineAsyncComponent(() => import('./RichTextModal.vue'))
const props = defineProps<{ modelValue: string; label?: string; links?: TextLinks }>()
const emit = defineEmits<{ 'update:modelValue': [value: string]; apply: [value: string, links: TextLinks] }>()
const { t } = usePageEditorI18n()
const editing = ref(false)
const openingError = ref(false)
const parsed = computed(() => readRichText(props.modelValue))
onErrorCaptured(error => { console.error('Rich-text editor failed to load', error); openingError.value = true; editing.value = false; return false })
function apply(value: string, links?: TextLinks) { if (links !== undefined) emit('apply', value, links); else emit('update:modelValue', value); editing.value = false }
</script>

<template>
  <div class="rich-field">
    <span class="label">{{ label || t('content') }}</span>
    <!-- Only a resource-free reconstructed subset, never authored HTML. -->
    <div v-if="modelValue" class="readout" v-html="parsed.preview" />
    <div v-else class="readout empty">{{ t('noContent') }}</div>
    <button type="button" class="edit-content" :disabled="parsed.unsupported" @click="editing = true; openingError = false">{{ t('editContent') }}<span class="i-carbon-edit" aria-hidden="true" /></button>
    <p v-if="parsed.unsupported" class="message">{{ t('sourceRequired') }}</p>
    <details class="source"><summary>{{ t('advanced') }}</summary><label><span>{{ t('htmlSource') }}</span><textarea :value="modelValue" rows="6" spellcheck="false" @input="emit('update:modelValue', ($event.target as HTMLTextAreaElement).value)" /></label></details>
    <Suspense v-if="editing">
      <RichTextModal :value="modelValue" :links="links" @apply="apply" @close="editing = false" />
      <template #fallback><p role="status">{{ t('loadingEditor') }}</p></template>
    </Suspense>
    <p v-if="openingError" role="alert">{{ t('editorLoadFailed') }}</p>
  </div>
</template>

<style scoped>
.rich-field { margin-bottom: 15px; min-width: 0; }
.label, .source label { display: block; font-size: 12px; margin-bottom: 6px; }
.readout { max-height: 168px; overflow: auto; overflow-wrap: anywhere; border: 1px solid var(--admin-border); border-radius: 5px; padding: 10px 12px; background: var(--admin-bg); font-size: 14px; line-height: 1.6; }
.readout :deep(p) { margin: 0 0 10px; }.readout :deep(h2), .readout :deep(h3), .readout :deep(h4) { font-size: 15px; margin: 12px 0 6px; }.readout :deep(ul), .readout :deep(ol) { padding-left: 22px; }.readout :deep(table) { border-collapse: collapse; width: 100%; }.readout :deep(td), .readout :deep(th) { border: 1px solid var(--admin-border); padding: 4px; }.readout :deep(pre) { white-space: pre-wrap; }
.edit-content { margin-top: 8px; width: 100%; display: flex; align-items: center; justify-content: space-between; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-surface); color: var(--admin-fg); padding: 8px 10px; min-height: 36px; cursor: pointer; font: inherit; font-size: 12px; }
.edit-content:disabled { cursor: default; opacity: .55; }.empty, .message { color: var(--admin-muted); }.message { font-size: 12px; line-height: 1.5; }
.source { margin-top: 10px; font-size: 12px; }.source summary { cursor: pointer; padding: 6px 0; }.source label span { display: block; margin: 8px 0 6px; }.source textarea { width: 100%; min-width: 0; resize: vertical; background: var(--admin-bg); color: var(--admin-fg); border: 1px solid var(--admin-border); padding: 10px; border-radius: 5px; font: 13px/1.5 monospace; }
:is(button,summary,textarea):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { .edit-content { min-height: 44px; }.source textarea { font-size: 16px; } }
</style>
