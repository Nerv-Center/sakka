<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import { generateJSON } from '@tiptap/core'
import { EditorContent, useEditor } from '@tiptap/vue-3'
import type { Node as DocumentNode } from '@tiptap/pm/model'
import BaseModal from '@/components/ui/BaseModal.vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import { readRichText, safeRichTextLink } from './rich-text'
import { richTextExtensions } from './rich-text-editor'
import { validateTextLinks, type TextLinks } from './rich-text-links'
import DestinationField from '@/components/navigation/DestinationField.vue'
import { useDestinationOwner } from '@/components/navigation/destination-context'
import type { LinkDestination } from '@/api/generated'

const props = defineProps<{ value: string; links?: TextLinks }>()
const emit = defineEmits<{ apply: [value: string, links?: TextLinks]; close: [] }>()
const { t } = usePageEditorI18n()
const parsed = readRichText(props.value)
const error = ref(parsed.unsupported ? t('sourceRequired') : '')
const owner = useDestinationOwner()
const links = ref<TextLinks>(JSON.parse(JSON.stringify(props.links ?? {})))
const portableLink = computed(() => linkValue.value.startsWith('#sakka-link-') && Object.hasOwn(links.value, linkValue.value.slice(12)) ? links.value[linkValue.value.slice(12)] : null)
const linkOpen = ref(false)
const tableOpen = ref(false)
const linkValue = ref('')
const transactionNumber = ref(0)
const linkId = useId()
let original: DocumentNode | undefined
const extensions = richTextExtensions()
const editor = useEditor({
  autofocus: 'start',
  extensions,
  content: generateJSON(parsed.unsupported ? '' : parsed.html, extensions),
  enableContentCheck: true,
  injectCSS: false,
  onTransaction: () => { transactionNumber.value++ },
  onContentError: () => { error.value = t('sourceRequired') },
  editorProps: {
    attributes: { role: 'textbox', 'aria-label': t('content'), 'aria-multiline': 'true', spellcheck: 'true' },
    transformPastedHTML: html => {
      if (!validateTextLinks(html, links.value)) { error.value = t('missingTextLink'); return '' }
      return readRichText(html).html
    },
  },
})
watch(editor, value => { if (value && !original) original = value.state.doc }, { flush: 'sync' })
const style = computed(() => { void transactionNumber.value; return editor.value?.isActive('heading') ? String(editor.value.getAttributes('heading').level) : 'paragraph' })
const inTable = computed(() => { void transactionNumber.value; return editor.value?.isActive('table') ?? false })
function active(name: string) { void transactionNumber.value; return editor.value?.isActive(name) ?? false }
function setStyle(value: string) {
  if (value === 'paragraph') editor.value?.chain().focus().setParagraph().run()
  else editor.value?.chain().focus().setHeading({ level: Number(value) as 2 | 3 | 4 }).run()
}
function openLink() {
  linkValue.value = String(editor.value?.getAttributes('link').href ?? '')
  linkOpen.value = !linkOpen.value; tableOpen.value = false; error.value = ''
}
function applyLink() {
  const href = linkValue.value.trim()
  if (!safeRichTextLink(href)) { error.value = t('invalidLink'); return }
  editor.value?.chain().focus().extendMarkRange('link').setLink({ href }).run()
  linkOpen.value = false; error.value = ''
}
function applyPortable(value: LinkDestination | null) {
  if (!value) { removeLink(); return }
  const id = `link-${crypto.randomUUID()}`
  links.value = { ...links.value, [id]: value }
  linkValue.value = `#sakka-link-${id}`
  applyLink()
}
function removeLink() { editor.value?.chain().focus().extendMarkRange('link').unsetLink().run(); linkOpen.value = false; error.value = '' }
function apply() {
  if (!editor.value || parsed.unsupported || error.value) return
  const html = original?.eq(editor.value.state.doc) ? props.value : readRichText(editor.value.getHTML()).html
  if (!validateTextLinks(html, links.value)) { error.value = t('missingTextLink'); return }
  if (props.links !== undefined || Object.keys(links.value).length) emit('apply', html, links.value)
  else emit('apply', html)
}
function tableAction(action: 'insertTable' | 'addRowAfter' | 'addColumnAfter' | 'deleteRow' | 'deleteColumn' | 'deleteTable' | 'toggleHeaderRow') {
  const chain = editor.value?.chain().focus()
  if (action === 'insertTable') chain?.insertTable({ rows: 3, cols: 2, withHeaderRow: true }).run()
  else chain?.[action]().run()
  tableOpen.value = false
}
</script>

<template>
  <BaseModal :title="t('editContent')" width="720px" initial-focus="[contenteditable=true]" @close="emit('close')">
    <div class="rich-modal">
      <div class="format-bar" role="group" :aria-label="t('textFormatting')">
        <select :value="style" :aria-label="t('textStyle')" :disabled="!editor" @change="setStyle(($event.target as HTMLSelectElement).value)"><option value="paragraph">{{ t('paragraph') }}</option><option v-for="level in [2,3,4]" :key="level" :value="level">{{ t('headingLevel', { level }) }}</option></select>
        <button type="button" :title="t('bold')" :aria-label="t('bold')" :aria-pressed="active('bold')" @click="editor?.chain().focus().toggleBold().run()"><span class="i-carbon-text-bold" aria-hidden="true" /></button>
        <button type="button" :title="t('italic')" :aria-label="t('italic')" :aria-pressed="active('italic')" @click="editor?.chain().focus().toggleItalic().run()"><span class="i-carbon-text-italic" aria-hidden="true" /></button>
        <span class="divider" aria-hidden="true" />
        <button type="button" :title="t('bulletList')" :aria-label="t('bulletList')" :aria-pressed="active('bulletList')" @click="editor?.chain().focus().toggleBulletList().run()"><span class="i-carbon-list-bulleted" aria-hidden="true" /></button>
        <button type="button" :title="t('orderedList')" :aria-label="t('orderedList')" :aria-pressed="active('orderedList')" @click="editor?.chain().focus().toggleOrderedList().run()"><span class="i-carbon-list-numbered" aria-hidden="true" /></button>
        <button type="button" :title="t('editLink')" :aria-label="t('editLink')" :aria-expanded="linkOpen" :aria-controls="linkId" @click="openLink"><span class="i-carbon-link" aria-hidden="true" /></button>
        <button type="button" :title="t('table')" :aria-label="t('table')" :aria-expanded="tableOpen" @click="tableOpen = !tableOpen; linkOpen = false"><span class="i-carbon-table" aria-hidden="true" /></button>
      </div>
      <form v-if="linkOpen" :id="linkId" class="link-form" @submit.prevent="applyLink">
        <DestinationField v-if="owner" :model-value="portableLink" :legacy-url="portableLink ? '' : linkValue" @update:model-value="applyPortable" />
        <template v-else><label><span>{{ t('linkUrl') }}</span><input v-model="linkValue" type="text" inputmode="url" :aria-invalid="!!error" @input="error = ''"></label><button type="submit" class="action">{{ t('applyLink') }}</button></template><button type="button" class="action" @click="removeLink">{{ t('removeLink') }}</button>
      </form>
      <div v-if="tableOpen" class="table-actions" role="group" :aria-label="t('table')">
        <button v-if="!inTable" type="button" class="action" @click="tableAction('insertTable')">{{ t('insertTable') }}</button>
        <template v-else><button v-for="action in (['addRowAfter','addColumnAfter','toggleHeaderRow','deleteRow','deleteColumn','deleteTable'] as const)" :key="action" type="button" class="action" @click="tableAction(action)">{{ t(action) }}</button></template>
      </div>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <EditorContent v-if="editor" :editor="editor" class="content-editor" />
      <p v-else class="loading" role="status">{{ t('loadingEditor') }}</p>
    </div>
    <template #footer><button type="button" class="action" @click="emit('close')">{{ t('cancel') }}</button><button type="button" class="action primary" :disabled="!editor || !!error || parsed.unsupported" @click="apply">{{ t('apply') }}</button></template>
  </BaseModal>
</template>

<style scoped>
.rich-modal { min-width: 0; }.format-bar { display: flex; flex-wrap: wrap; gap: 3px; align-items: center; padding: 8px; border-bottom: 1px solid var(--admin-border); }
.format-bar button { display: grid; place-items: center; min-width: 36px; height: 36px; padding: 7px; border: 1px solid transparent; border-radius: 4px; color: var(--admin-fg); background: transparent; cursor: pointer; }.format-bar button span { display: block; width: 18px; height: 18px; }.format-bar button:hover { background: var(--admin-bg); }.format-bar button[aria-pressed=true] { background: var(--admin-accent); color: var(--admin-accent-fg, #fff); }
.format-bar select { min-width: 0; max-width: 145px; height: 36px; padding: 5px; border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-surface); color: var(--admin-fg); font: inherit; font-size: 13px; }.divider { border-left: 1px solid var(--admin-border); height: 22px; margin: 0 3px; }
.action { min-height: 36px; padding: 8px 12px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-surface); color: var(--admin-fg); font: inherit; font-size: 13px; cursor: pointer; }.primary { background: var(--admin-accent); border-color: var(--admin-accent); color: var(--admin-accent-fg, #fff); }.action:disabled { cursor: default; opacity: .5; }
.content-editor { background: var(--admin-bg); overflow: auto; max-height: 58dvh; }.content-editor :deep(.tiptap) { min-height: 300px; padding: 20px; white-space: pre-wrap; outline-offset: -3px; font: 16px/1.65 var(--font-ui, system-ui, sans-serif); color: var(--admin-fg); overflow-wrap: anywhere; }.content-editor :deep(p) { margin: 0 0 14px; }.content-editor :deep(h2) { font-size: 24px; }.content-editor :deep(h3) { font-size: 20px; }.content-editor :deep(h4) { font-size: 18px; }.content-editor :deep(ul), .content-editor :deep(ol) { padding-left: 24px; }.content-editor :deep(a) { color: var(--admin-accent); text-decoration: underline; }.content-editor :deep(table) { border-collapse: collapse; width: 100%; table-layout: fixed; }.content-editor :deep(td),.content-editor :deep(th) { border: 1px solid var(--admin-border); padding: 8px; position: relative; vertical-align: top; }.content-editor :deep(.selectedCell) { background: var(--admin-accent-soft); }.content-editor :deep(pre) { white-space: pre-wrap; }.content-editor :deep(blockquote) { margin-left: 0; padding-left: 16px; border-left: 3px solid var(--admin-border); }
.link-form, .table-actions { padding: 12px; display: flex; flex-wrap: wrap; align-items: flex-end; gap: 8px; border-bottom: 1px solid var(--admin-border); }.link-form label { flex: 1; min-width: 160px; font-size: 12px; }.link-form label span { display: block; margin-bottom: 5px; }.link-form input { width: 100%; padding: 9px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 14px; }
.error, .loading { padding: 12px 18px; font-size: 13px; }.error { color: var(--admin-danger, #e47777); }
:is(button,input,select):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@media(max-width:600px) { .format-bar button, .format-bar select,.action { min-width: 44px; min-height: 44px; }.link-form input { font-size: 16px; }.content-editor :deep(.tiptap) { padding: 16px; }.content-editor { max-height: 55dvh; } }
</style>
