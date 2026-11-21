<script setup lang="ts">
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useId } from 'vue'
import { parseClipboardTable, TABLE_LIMITS, type InlineRun, type ParsedTable } from '../../editor/visual/clipboard'
import { encodeTableInput } from '../../editor/visual/table-content'
import type { ImportProvenance } from '../../editor/visual/types'

const { t } = useWritingEditorI18n()
defineProps<{ insertionError?: string }>()
const emit = defineEmits<{ close: []; insert: [value: { input: ParsedTable; provenance?: ImportProvenance }] }>()
const titleId = useId(), dataId = useId(), fileId = useId()
const dialog = ref<HTMLDialogElement>(), tab = ref<'new' | 'paste' | 'import'>('new')
const rows = ref(3), columns = ref(3), header = ref(true), text = ref(''), error = ref(''), loading = ref(false)
const pasted = shallowRef<ParsedTable>(), fileData = shallowRef<ParsedTable>(), provenance = shallowRef<ImportProvenance>()
let generation = 0, returnFocus: HTMLElement | undefined
const preview = computed(() => fileData.value?.rows.slice(0, 5).map(row => row.slice(0, 6).map(cell => plain(cell).slice(0, 160))) ?? [])
function plain(runs: InlineRun[]): string { return runs.map(run => run.kind === 'text' ? run.text : run.kind === 'break' ? '\n' : plain(run.children)).join('') }

function selectTab(next: typeof tab.value) {
  tab.value = next; error.value = ''
  if (next !== 'import') { generation++; loading.value = false }
}
function inputChanged() { pasted.value = undefined; error.value = '' }
function parse(text: string, html?: string): ParsedTable | undefined {
  const result = parseClipboardTable({ text, html }, TABLE_LIMITS)
  if ('kind' in result) { error.value = t(`table.error.${result.reason}`, { source: t('table.dataName') }); return undefined }
  return result
}
function paste(event: ClipboardEvent) {
  if (!event.clipboardData) return
  event.preventDefault(); error.value = ''
  const value = event.clipboardData.getData('text/plain')
  const parsed = parse(value, event.clipboardData.getData('text/html'))
  if (parsed) { text.value = value; pasted.value = parsed }
}
async function loadFile(event: Event) {
  const file = (event.target as HTMLInputElement).files?.[0], current = ++generation
  error.value = ''; fileData.value = undefined; provenance.value = undefined; loading.value = false
  if (!file) return
  if (file.size > TABLE_LIMITS.maxInputBytes) { error.value = t('table.fileTooLarge'); return }
  loading.value = true
  try {
    const bytes = await file.arrayBuffer()
    if (current !== generation) return
    if (bytes.byteLength > TABLE_LIMITS.maxInputBytes) { error.value = t('table.fileTooLarge'); return }
    let value: string
    try { value = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes) }
    catch { error.value = t('table.notUtf8'); return }
    const parsed = parse(value)
    if (parsed) { fileData.value = parsed; provenance.value = { label: file.name, importedAt: new Date().toISOString() } }
  } catch { if (current === generation) error.value = t('table.unreadable') }
  finally { if (current === generation) loading.value = false }
}
function insert() {
  if (loading.value || error.value) return
  let input: ParsedTable | undefined
  if (tab.value === 'new') {
    if (!Number.isInteger(rows.value) || !Number.isInteger(columns.value) || rows.value < 1 || columns.value < 1 || rows.value > TABLE_LIMITS.maxRows || columns.value > TABLE_LIMITS.maxColumns || rows.value * columns.value > TABLE_LIMITS.maxCells) {
      error.value = t('table.limits'); return
    }
    input = { header: header.value, rows: Array.from({ length: rows.value }, () => Array.from({ length: columns.value }, () => [])) }
  } else if (tab.value === 'paste') input = pasted.value ?? parse(text.value)
  else input = fileData.value
  if (!input) { if (!error.value) error.value = t('table.needsFile'); return }
  const encoded = encodeTableInput(input)
  if ('code' in encoded) { error.value = encoded.code === 'limit' ? t('table.tooLarge') : t('table.unsupported'); return }
  emit('insert', { input, ...(tab.value === 'import' && provenance.value ? { provenance: provenance.value } : {}) })
}
onMounted(async () => {
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : undefined
  dialog.value?.showModal()
  await nextTick(); dialog.value?.querySelector<HTMLInputElement>('input')?.focus()
})
onBeforeUnmount(() => { generation++; dialog.value?.close(); if (returnFocus?.isConnected) returnFocus.focus() })
</script>

<template>
  <dialog ref="dialog" class="table-import-dialog" :aria-labelledby="titleId" @cancel.prevent="emit('close')">
    <form @submit.prevent="insert">
      <div class="modal-heading">
        <h2 :id="titleId">{{ t('table.title') }}</h2>
        <button type="button" class="close-button" :aria-label="t('table.close')" @click="emit('close')"><span class="i-carbon-close" aria-hidden="true"></span></button>
      </div>
      <div class="modal-tabs" :aria-label="t('table.inputLabel')">
        <button type="button" data-tab="new" :aria-pressed="tab === 'new'" @click="selectTab('new')">{{ t('table.tabNew') }}</button>
        <button type="button" data-tab="paste" :aria-pressed="tab === 'paste'" @click="selectTab('paste')">{{ t('table.tabPaste') }}</button>
        <button type="button" data-tab="import" :aria-pressed="tab === 'import'" @click="selectTab('import')">{{ t('table.tabImport') }}</button>
      </div>
      <div v-if="tab === 'new'">
        <div class="field-pair">
          <label>{{ t('table.rows') }}<input v-model.number="rows" :aria-label="t('table.rows')" type="number" min="1" :max="TABLE_LIMITS.maxRows" required @input="error = ''"></label>
          <label>{{ t('table.columns') }}<input v-model.number="columns" :aria-label="t('table.columns')" type="number" min="1" :max="TABLE_LIMITS.maxColumns" required @input="error = ''"></label>
        </div>
        <label class="check-label"><input v-model="header" type="checkbox">{{ t('table.header') }}</label>
      </div>
      <div v-else-if="tab === 'paste'">
        <label :for="dataId">{{ t('table.data') }}</label>
        <textarea :id="dataId" v-model="text" rows="6" :placeholder="t('table.pastePlaceholder')" @input="inputChanged" @paste="paste"></textarea>
        <p class="field-hint">{{ t('table.pasteHint') }}</p>
      </div>
      <div v-else class="file-choice" :aria-busy="loading">
        <label :for="fileId">{{ t('table.chooseFile') }}</label>
        <input :id="fileId" type="file" accept=".csv,.tsv,text/csv,text/tab-separated-values" @change="loadFile">
        <p v-if="loading" class="import-status" role="status">{{ t('table.loading') }}</p>
        <div v-else-if="fileData" class="import-preview">
          <p>{{ t('table.size', { rows: t('table.rowCount', fileData.rows.length), columns: t('table.columnCount', fileData.rows[0]?.length ?? 0) }) }}</p>
          <div class="preview-scroll"><table :aria-label="t('table.previewLabel')"><tbody><tr v-for="(row, index) in preview" :key="index"><td v-for="(cell, column) in row" :key="column">{{ cell }}</td></tr></tbody></table></div>
        </div>
      </div>
      <p v-if="error || insertionError" class="field-error" role="alert">{{ error || insertionError }}</p>
      <div class="modal-actions">
        <button type="button" @click="emit('close')">{{ t('table.cancel') }}</button>
        <button class="primary" type="submit" :disabled="loading || (tab === 'import' && !fileData)">{{ t('table.insert') }}</button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.table-import-dialog { box-sizing: border-box; width: calc(100% - 32px); max-width: 580px; max-height: calc(100dvh - 40px); margin: auto; overflow: auto; padding: 25px; border: 1px solid var(--admin-control-border); border-radius: 8px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 22px 90px #0004; font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; }
.table-import-dialog::backdrop { background: rgb(7 16 30 / .55); }
.modal-heading { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 22px; }
h2 { margin: 0; font: 600 23px/1.25 var(--admin-font-display); letter-spacing: -.01em; }
button { min-height: 38px; padding: 7px 16px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; cursor: pointer; }
button:disabled { opacity: .55; cursor: default; }
button:focus-visible, input:focus-visible, textarea:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.close-button { display: grid; place-items: center; width: 34px; height: 34px; min-height: 34px; padding: 0; border: 0; background: transparent; color: var(--admin-muted); }
.close-button span { display: block; width: 20px; height: 20px; }
.close-button:hover { background: var(--admin-accent-soft); }
.modal-tabs { display: flex; gap: 18px; border-bottom: 1px solid var(--admin-border); margin-bottom: 22px; }
.modal-tabs button { padding: 10px 0; border: 0; border-bottom: 2px solid transparent; border-radius: 0; background: transparent; color: var(--admin-muted); font-size: 12px; }
.modal-tabs button[aria-pressed='true'] { border-bottom-color: var(--admin-accent); color: var(--admin-accent); font-weight: 600; }
label { display: block; margin: 14px 0 6px; font-size: 12px; font-weight: 500; }
input:not([type='checkbox']):not([type='file']), textarea { box-sizing: border-box; width: 100%; max-width: 100%; min-height: 40px; margin-top: 6px; padding: 10px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 13px; }
textarea { resize: vertical; }
.field-pair { display: grid; grid-template-columns: 1fr 1fr; gap: 18px; }
.field-pair label { margin-top: 0; }
.check-label { display: flex; align-items: center; gap: 8px; min-height: 28px; margin-top: 18px; }
input[type='checkbox'] { width: 16px; height: 16px; accent-color: var(--admin-accent); }
.field-hint { margin: 7px 0; color: var(--admin-muted); font-size: 11px; }
.file-choice input { max-width: 100%; font-size: 12px; }
.file-choice input::file-selector-button { padding: 8px 10px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); margin-right: 10px; cursor: pointer; }
.import-preview { margin: 16px 0 0; padding: 10px 12px; border: 1px solid var(--admin-border); background: var(--admin-bg); font-size: 12px; }
.import-preview p { margin: 0 0 8px; }
.preview-scroll { overflow: auto; max-height: 180px; }
.preview-scroll table { width: 100%; border-collapse: collapse; }
.preview-scroll td { min-width: 70px; max-width: 200px; padding: 4px 6px; border: 1px solid var(--admin-border); white-space: pre-wrap; overflow-wrap: anywhere; }
.import-status { color: var(--admin-muted); }
.field-error { margin: 15px 0 0; color: var(--admin-danger); font-size: 12px; }
.modal-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 25px; padding-top: 20px; border-top: 1px solid var(--admin-border); }
.primary { border-color: var(--admin-accent); background: var(--admin-accent); color: var(--admin-accent-fg); }
@media (max-width: 700px) {
  .table-import-dialog { padding: 20px; }
  button, .close-button, .check-label, .file-choice input::file-selector-button { min-height: 44px; }
  .close-button { width: 44px; height: 44px; }
}
</style>
