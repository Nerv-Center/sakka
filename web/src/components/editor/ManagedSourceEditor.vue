<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { EditorSelection } from '@codemirror/state'
import { useCodemirror } from '../../composables/useCodemirror'
import { createCoordinates } from '../../editor/visual/source-coordinates'
import type { EditRejected, RawSelection, SourceSession } from '../../editor/visual/document-types'
const props = defineProps<{ session: SourceSession; active: boolean; space: string; category: string; slug: string; lsp?: { enabled: boolean; projectRootUri: string } }>()
const emit = defineEmits<{ selection: [value: RawSelection]; rejected: [error: EditRejected]; save: [] }>()
const body = ref(props.session.snapshot().document.body), sourceSession = shallowRef<SourceSession | null>(props.session)
const cm = useCodemirror({ body, sourceSession, onDocChanged() {}, onSave: () => { emit('save'); return true },
  onSourceRejected: error => emit('rejected', error), onSelectionChange: () => { const current = selection(); if (current) emit('selection', current) } })
const editorRef = cm.editorRef
function selection(): RawSelection | undefined {
  const selected = cm.editorView.value?.state.selection.main
  if (!selected) return
  const coordinates = createCoordinates(props.session.snapshot().document.body)
  const anchor = coordinates.viewToRawByte(selected.anchor), head = coordinates.viewToRawByte(selected.head)
  return typeof anchor === 'number' && typeof head === 'number' ? { anchor, head, affinity: selected.assoc < 0 ? 'before' : 'after' } : undefined
}
function restoreSelection(value: RawSelection) {
  const coordinates = createCoordinates(props.session.snapshot().document.body), anchor = coordinates.rawByteToView(value.anchor), head = coordinates.rawByteToView(value.head)
  if (typeof anchor !== 'number' || typeof head !== 'number') return false
  cm.editorView.value?.dispatch({ selection: EditorSelection.create([EditorSelection.range(anchor, head)]), scrollIntoView: true })
  return true
}
const settled = () => cm.settled()
onMounted(async () => {
  await cm.init({ enabled: props.lsp?.enabled ?? false, projectRootUri: props.lsp?.projectRootUri ?? '', space: props.space, category: props.category, slug: props.slug })
  cm.editorView.value?.contentDOM.setAttribute('aria-label', 'Typst source')
})
watch(() => props.active, async active => { if (active) { await nextTick(); cm.editorView.value?.requestMeasure() } })
onBeforeUnmount(cm.destroy)
defineExpose({ selection, restoreSelection, settled, composing: cm.composing, focus: () => cm.editorView.value?.focus() })
</script>
<template><section class="managed-source" aria-label="Typst source editor"><div ref="editorRef" class="source-content"></div></section></template>
<style scoped>
.managed-source { height: 100%; min-height: 400px; min-width: 0; }
.source-content { height: 100%; min-height: 400px; }
.source-content :deep(.cm-editor) { min-height: 400px; }
.source-content :deep(.cm-content) { padding-block: 24px 80px; }
.source-content :deep(.cm-scroller) { overflow: auto; }
</style>