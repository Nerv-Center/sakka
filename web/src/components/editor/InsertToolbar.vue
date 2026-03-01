<script setup lang="ts">
import { type EditorView } from '@codemirror/view'
import { type ShallowRef } from 'vue'

const props = defineProps<{
  editorView: ShallowRef<EditorView | null>
}>()

const emit = defineEmits<{
  'open-media-picker': []
}>()

function insertSnippet(snippet: string, cursorOffset?: number) {
  const view = props.editorView.value
  if (!view) return
  const { from, to } = view.state.selection.main
  view.dispatch({
    changes: { from, to, insert: snippet },
    selection: cursorOffset != null
      ? { anchor: from + cursorOffset }
      : { anchor: from + snippet.length },
  })
  view.focus()
}

function insertHeading() {
  const view = props.editorView.value
  if (!view) return
  const { from } = view.state.selection.main
  const line = view.state.doc.lineAt(from)
  const match = line.text.match(/^(=+)\s/)
  if (match) {
    view.dispatch({
      changes: { from: line.from, to: line.from + match[1].length, insert: match[1] + '=' },
    })
  } else {
    view.dispatch({
      changes: { from: line.from, insert: '= ' },
    })
  }
  view.focus()
}

function insertBold() {
  const view = props.editorView.value
  if (!view) return
  const { from, to } = view.state.selection.main
  const selected = view.state.sliceDoc(from, to)
  if (selected) {
    const snippet = `*${selected}*`
    view.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + 1, head: from + 1 + selected.length },
    })
  } else {
    view.dispatch({
      changes: { from, to, insert: '**' },
      selection: { anchor: from + 1 },
    })
  }
  view.focus()
}

function insertItalic() {
  const view = props.editorView.value
  if (!view) return
  const { from, to } = view.state.selection.main
  const selected = view.state.sliceDoc(from, to)
  if (selected) {
    const snippet = `_${selected}_`
    view.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + 1, head: from + 1 + selected.length },
    })
  } else {
    view.dispatch({
      changes: { from, to, insert: '__' },
      selection: { anchor: from + 1 },
    })
  }
  view.focus()
}

function insertLink() {
  const view = props.editorView.value
  if (!view) return
  const { from, to } = view.state.selection.main
  const selected = view.state.sliceDoc(from, to)
  if (selected) {
    const snippet = `#link("url")[${selected}]\n`
    view.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + 7, head: from + 10 },
    })
    view.focus()
  } else {
    insertSnippet('#link("url")[text]\n', 7)
  }
}

function insertTable() {
  insertSnippet('#sort-table(\n  headers: ([Col 1], [Col 2]),\n  (\n    ([Data], [Data]),\n  ),\n)\n', 23)
}

function insertAccordion() {
  insertSnippet('#accordion("Title")[Content]\n', 12)
}

function insertYoutube() {
  insertSnippet('#youtube("")', 10)
}
</script>

<template>
  <div class="px-4 py-1.5 bg-gray-50 border-b border-gray-200 flex items-center gap-1 shrink-0">
    <!-- Text formatting -->
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert heading"
      @click="insertHeading"
    >
      <div class="i-carbon-text-bold text-sm"></div>
      Heading
    </button>
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Bold"
      @click="insertBold"
    >
      <div class="i-carbon-text-bold text-sm font-black"></div>
      Bold
    </button>
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1 italic"
      title="Italic"
      @click="insertItalic"
    >
      <div class="i-carbon-text-italic text-sm"></div>
      Italic
    </button>

    <div class="w-px h-4 bg-gray-300 mx-1"></div>

    <!-- Components -->
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert table"
      @click="insertTable"
    >
      <div class="i-carbon-table text-sm"></div>
      Table
    </button>
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert accordion"
      @click="insertAccordion"
    >
      <div class="i-carbon-list text-sm"></div>
      Accordion
    </button>

    <div class="w-px h-4 bg-gray-300 mx-1"></div>

    <!-- Objects -->
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert image (Ctrl+M)"
      @click="emit('open-media-picker')"
    >
      <div class="i-carbon-image text-sm"></div>
      Image
    </button>
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert link"
      @click="insertLink"
    >
      <div class="i-carbon-link text-sm"></div>
      Link
    </button>
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert YouTube embed"
      @click="insertYoutube"
    >
      <div class="i-carbon-video text-sm"></div>
      YouTube
    </button>
  </div>
</template>
