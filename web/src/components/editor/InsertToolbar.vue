<script setup lang="ts">
import { type EditorView } from '@codemirror/view'
import { ref, onMounted, type ShallowRef } from 'vue'
import { getSnippets, type SnippetDef } from '@/api/client'
import { ensureSakkaImport } from '@/editor/ensureImport'

const props = defineProps<{
  editorView: EditorView | ShallowRef<EditorView | null> | null
}>()

const emit = defineEmits<{
  'open-media-picker': [mode?: 'single' | 'carousel' | 'compare']
  'import-file': [content: string]
}>()

const builtinSnippets = ref<SnippetDef[]>([])
const customSnippets = ref<SnippetDef[]>([])

onMounted(async () => {
  try {
    const all = await getSnippets()
    builtinSnippets.value = all.filter(s => s.builtin)
    customSnippets.value = all.filter(s => !s.builtin)
  } catch {
    // Fallback — hardcoded built-ins if API fails
    builtinSnippets.value = [
      { label: 'Table', icon: 'table', template: '#sort-table(\n  headers: ([Col 1], [Col 2]),\n  (\n    ([Data], [Data]),\n  ),\n)\n', cursor: 23, builtin: true },
      { label: 'Accordion', icon: 'list', template: '#accordion("Title")[Content]\n', cursor: 12, builtin: true },
      { label: 'Spoiler', icon: 'view-off', template: '#spoiler[Content]\n', cursor: 9, builtin: true },
      { label: 'Carousel', icon: 'carousel-horizontal', template: '#carousel(media("image1.jpg"), media("image2.jpg"), media("image3.jpg"))\n', cursor: 16, builtin: true },
      { label: 'Compare', icon: 'compare', template: '#compare("before.jpg", "after.jpg")\n', cursor: 10, builtin: true },
      { label: 'Media+Text', icon: 'split-screen', template: '#grid(\n  columns: (auto, 1fr),\n  gutter: 12pt,\n  media("image.jpg", width: 100%),\n  [\n    *Title*\\\n    _Description_\n\n    Content\n  ],\n)\n', cursor: 66, builtin: true },
    ]
  }
})

/** Known sakka.typ helpers — snippet templates starting with these
 *  will auto-add the import if missing. */
const SAKKA_HELPERS = ['accordion', 'spoiler', 'sort-table', 'media', 'youtube', 'carousel', 'compare', 'web-img', 'wikilink']

function getView(): EditorView | null {
  const ev = props.editorView
  if (!ev) return null
  // Handle both ShallowRef and raw EditorView
  if ('value' in ev) return ev.value
  return ev
}

function insertSnippet(snippet: string, cursorOffset?: number) {
  const view = getView()
  if (!view) return

  // Auto-import: if snippet uses a sakka.typ helper, ensure the import exists
  const fnMatch = snippet.match(/^#([\w-]+)/)
  if (fnMatch && SAKKA_HELPERS.includes(fnMatch[1])) {
    ensureSakkaImport(view, fnMatch[1])
  }

  const { from, to } = view.state.selection.main
  const selected = view.state.sliceDoc(from, to)

  // If text is selected and the snippet has a content placeholder, wrap the selection
  let finalSnippet = snippet
  if (selected && snippet.includes('Content')) {
    finalSnippet = snippet.replace('Content', selected)
  }

  // Block-level snippets (starting with #) should go on a new line
  // to avoid inserting inside an existing expression
  const isBlock = finalSnippet.startsWith('#')
  if (isBlock && !selected) {
    const line = view.state.doc.lineAt(from)
    const lineText = line.text.trim()
    if (lineText) {
      // Current line has content — skip past multi-line expression, insert after
      let lineNum = line.number
      const totalLines = view.state.doc.lines
      while (lineNum < totalLines) {
        const nextLine = view.state.doc.line(lineNum + 1)
        if (!nextLine.text.trim() || !nextLine.text.match(/^\s/)) break
        lineNum++
      }
      const endLine = view.state.doc.line(lineNum)
      const insertAt = endLine.to
      view.dispatch({
        changes: { from: insertAt, insert: '\n' + finalSnippet },
        selection: cursorOffset != null
          ? { anchor: insertAt + 1 + cursorOffset }
          : { anchor: insertAt + 1 + finalSnippet.length },
      })
      view.focus()
      return
    }
  }

  view.dispatch({
    changes: { from, to, insert: finalSnippet },
    selection: cursorOffset != null
      ? { anchor: from + cursorOffset }
      : { anchor: from + finalSnippet.length },
  })
  view.focus()
}

function handleSnippetClick(s: SnippetDef) {
  // Carousel and Compare open media picker in multi-select mode
  if (s.label === 'Carousel') { emit('open-media-picker', 'carousel'); return }
  if (s.label === 'Compare') { emit('open-media-picker', 'compare'); return }
  insertSnippet(s.template, s.cursor)
}

function insertHeading() {
  const view = getView()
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
  const view = getView()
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
  const view = getView()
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

const fileInputRef = ref<HTMLInputElement | null>(null)

function triggerImport() {
  fileInputRef.value?.click()
}

function handleFileImport(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  input.value = '' // reset so same file can be re-imported
  const reader = new FileReader()
  reader.onload = () => {
    if (typeof reader.result === 'string') {
      emit('import-file', reader.result)
    }
  }
  reader.readAsText(file)
}

function insertLink() {
  const view = getView()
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

    <!-- Media + Link (special behavior, not simple snippets) -->
    <button
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      title="Insert media (Ctrl+M)"
      @click="emit('open-media-picker')"
    >
      <div class="i-carbon-image text-sm"></div>
      Media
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
      title="Import .typ file"
      @click="triggerImport"
    >
      <div class="i-carbon-document-import text-sm"></div>
      Import
    </button>
    <input
      ref="fileInputRef"
      type="file"
      accept=".typ"
      class="hidden"
      @change="handleFileImport"
    />

    <div v-if="builtinSnippets.length" class="w-px h-4 bg-gray-300 mx-1"></div>

    <!-- Built-in snippets (from API) -->
    <button
      v-for="s in builtinSnippets"
      :key="s.label"
      class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-gray-500 hover:text-gray-900 hover:bg-gray-200 transition-colors flex items-center gap-1"
      :title="`Insert ${s.label.toLowerCase()}`"
      @click="handleSnippetClick(s)"
    >
      <div :class="`i-carbon-${s.icon} text-sm`"></div>
      {{ s.label }}
    </button>

    <!-- Custom snippets (from config, visually distinguished) -->
    <template v-if="customSnippets.length">
      <div class="w-px h-4 bg-gray-300 mx-1"></div>
      <button
        v-for="s in customSnippets"
        :key="s.label"
        class="text-xs px-2 py-1 rounded bg-transparent border-none cursor-pointer text-indigo-500 hover:text-indigo-700 hover:bg-indigo-50 transition-colors flex items-center gap-1"
        :title="`Insert ${s.label.toLowerCase()}`"
        @click="insertSnippet(s.template, s.cursor)"
      >
        <div :class="`i-carbon-${s.icon} text-sm`"></div>
        {{ s.label }}
      </button>
    </template>
  </div>
</template>
