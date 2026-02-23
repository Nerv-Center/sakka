<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { markdown } from '@codemirror/lang-markdown'
import { oneDark } from '@codemirror/theme-one-dark'
import { MergeView } from '@codemirror/merge'
import { gutterDiffExtension, setBaseline } from '../editor/gutterDiff'
import {
  getPost, createPost, updatePost, deletePost,
  listSpaces, listCategories, preview as apiPreview,
  getPostHistory, getPostVersion,
} from '../api/client'
import type { SpaceInfo, CategoryInfo, VersionEntry, VersionContent } from '../api/types'

const route = useRoute()
const router = useRouter()

// --- Route params ---
const paramSpace = route.params.space as string | undefined
const paramCategory = route.params.category as string | undefined
const paramSlug = route.params.slug as string | undefined
const isNew = !paramSlug

// --- Form state ---
const title = ref('')
const selectedSpace = ref(paramSpace ?? '')
const selectedCategory = ref(paramCategory ?? '')
const date = ref(new Date().toISOString().slice(0, 10))
const tags = ref<string[]>([])
const tagInput = ref('')
const draft = ref(true)
const summary = ref('')
const series = ref('')
const episode = ref<number | null>(null)
const refs = ref<string[]>([])
const refInput = ref('')
const defaultBody = '#import "sakka.typ": youtube, web-img, accordion, sort-table\n\n'
const body = ref(isNew ? defaultBody : '')

// --- UI state ---
const loading = ref(!isNew)
const saving = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved' | 'unsaved'>('idle')
const showPreview = ref(false)
const showMetadata = ref(false)
const previewHtml = ref('')
const previewStatus = ref<'idle' | 'compiling' | 'ok' | 'error'>('idle')
const showHistory = ref(false)
const historyEntries = ref<VersionEntry[]>([])
const historyLoading = ref(false)
const diffMode = ref(false)
const diffVersionId = ref<string | null>(null)
const diffVersionLabel = ref('')
const diffVersionData = ref<VersionContent | null>(null)
const diffLoading = ref(false)
const restoringVersion = ref(false)
const diffOldLeft = ref(localStorage.getItem('sakka_diff_side') !== 'new-left')

// --- Dropdown data ---
const allSpaces = ref<SpaceInfo[]>([])
const categories = ref<CategoryInfo[]>([])

// --- CodeMirror ---
const editorRef = ref<HTMLElement | null>(null)
let editorView: EditorView | null = null
let previewTimer: ReturnType<typeof setTimeout> | null = null

// --- MergeView ---
const mergeRef = ref<HTMLElement | null>(null)
let mergeView: MergeView | null = null

// Track if post has been saved at least once (for edit mode)
const slug = ref(paramSlug ?? '')

const isEditing = computed(() => !!slug.value)
const canSave = computed(() =>
  title.value.trim() !== '' &&
  selectedSpace.value !== '' &&
  selectedCategory.value !== '' &&
  !saving.value &&
  !(isEditing.value && saveStatus.value === 'saved')
)

// --- Load spaces + categories ---
onMounted(async () => {
  try {
    allSpaces.value = await listSpaces()

    // If space is set (from route or selection), load its categories
    if (selectedSpace.value) {
      categories.value = await listCategories(selectedSpace.value)
    }

    // Load existing post if editing
    if (paramSpace && paramCategory && paramSlug) {
      const post = await getPost(paramSpace, paramCategory, paramSlug)
      title.value = post.title
      date.value = post.date
      tags.value = [...post.tags]
      draft.value = post.draft
      summary.value = post.summary ?? ''
      body.value = post.body
      slug.value = paramSlug
    }
  } catch (e: any) {
    error.value = e.message || 'Failed to load'
  } finally {
    loading.value = false
    await nextTick()
    initEditor()
  }

  window.addEventListener('keydown', handleKeydown)
})

// When space changes, reload categories
watch(selectedSpace, async (sb) => {
  if (!sb) {
    categories.value = []
    selectedCategory.value = ''
    return
  }
  try {
    categories.value = await listCategories(sb)
    // Reset category if not in new list
    if (!categories.value.some(c => c.slug === selectedCategory.value)) {
      selectedCategory.value = ''
    }
  } catch {
    categories.value = []
  }
})

// --- CodeMirror init ---
function initEditor() {
  if (!editorRef.value || editorView) return

  const state = EditorState.create({
    doc: body.value,
    extensions: [
      lineNumbers(),
      history(),
      keymap.of([
        { key: 'Mod-s', run: () => { save(); return true }, preventDefault: true },
        ...defaultKeymap,
        ...historyKeymap,
      ]),
      markdown(),
      oneDark,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          body.value = update.state.doc.toString()
          markDirty()
          schedulePreview()
        }
      }),
      gutterDiffExtension(),
      EditorView.theme({
        '&': { height: '100%' },
        '.cm-scroller': { overflow: 'auto' },
      }),
    ],
  })

  editorView = new EditorView({
    state,
    parent: editorRef.value,
  })
}

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown)
  editorView?.destroy()
  destroyMergeView()
  if (previewTimer) clearTimeout(previewTimer)
})

// --- Dirty tracking ---
function markDirty() {
  if (saveStatus.value !== 'unsaved') {
    saveStatus.value = 'unsaved'
  }
}

// Mark dirty on frontmatter changes
watch([title, selectedSpace, selectedCategory, date, tags, draft, summary, series, episode, refs], () => {
  if (!loading.value) markDirty()
}, { deep: true })

// --- Preview ---
function schedulePreview() {
  if (!showPreview.value) return
  if (previewTimer) clearTimeout(previewTimer)
  previewTimer = setTimeout(() => compilePreview(), 400)
}

async function compilePreview() {
  const src = body.value
  if (!src.trim()) {
    previewHtml.value = '<p style="color:#999">Write something to see a preview...</p>'
    previewStatus.value = 'idle'
    return
  }

  previewStatus.value = 'compiling'
  try {
    const result = await apiPreview({ body: src })
    previewHtml.value = result.html
    previewStatus.value = 'ok'
  } catch (e: any) {
    const msg = (e.message || 'Preview failed')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
    previewHtml.value = `<p style="color:#e53e3e">${msg}</p>`
    previewStatus.value = 'error'
  }
}

watch(showPreview, (on) => {
  if (on) {
    showHistory.value = false
    compilePreview()
  }
})

// --- Version History ---
watch(showHistory, (on) => {
  if (on) {
    showPreview.value = false
    loadHistory()
  } else {
    exitDiffMode()
  }
})

async function loadHistory() {
  if (!selectedSpace.value || !selectedCategory.value || !slug.value) return
  historyLoading.value = true
  try {
    historyEntries.value = await getPostHistory(selectedSpace.value, selectedCategory.value, slug.value)
  } catch {
    historyEntries.value = []
  } finally {
    historyLoading.value = false
  }
}

// --- Diff mode ---

async function enterDiffMode(entry: VersionEntry) {
  if (diffMode.value && diffVersionId.value === entry.full_id) {
    exitDiffMode()
    return
  }

  const wasInDiffMode = diffMode.value
  diffLoading.value = true
  diffVersionId.value = entry.full_id
  diffVersionLabel.value = `${commitLabel(entry.message)} — ${formatTimestamp(entry.timestamp)}`

  try {
    const version = await getPostVersion(
      entry.full_id,
      selectedSpace.value,
      selectedCategory.value,
      slug.value,
    )
    diffVersionData.value = version

    // Enter diff mode only after data is ready (avoids flash)
    if (!wasInDiffMode) {
      diffMode.value = true
    }

    await nextTick()
    createMergeView()
  } catch (e: any) {
    error.value = e.message || 'Failed to load version'
    if (!wasInDiffMode) {
      diffVersionId.value = null
      diffVersionLabel.value = ''
    }
  } finally {
    diffLoading.value = false
  }
}

function createMergeView() {
  destroyMergeView()
  if (!mergeRef.value || !diffVersionData.value) return

  const sharedExtensions = [
    lineNumbers(),
    markdown(),
    oneDark,
    EditorState.readOnly.of(true),
    EditorView.editable.of(false),
    EditorView.theme({
      '&': { height: '100%' },
      '.cm-scroller': { overflow: 'auto' },
    }),
  ]

  const oldDoc = diffVersionData.value.body
  const newDoc = body.value
  const leftDoc = diffOldLeft.value ? oldDoc : newDoc
  const rightDoc = diffOldLeft.value ? newDoc : oldDoc

  mergeView = new MergeView({
    a: {
      doc: leftDoc,
      extensions: sharedExtensions,
    },
    b: {
      doc: rightDoc,
      extensions: sharedExtensions,
    },
    parent: mergeRef.value,
    highlightChanges: true,
    gutter: true,
  })
}

function destroyMergeView() {
  if (mergeView) {
    mergeView.destroy()
    mergeView = null
  }
}

function toggleDiffSide() {
  diffOldLeft.value = !diffOldLeft.value
  localStorage.setItem('sakka_diff_side', diffOldLeft.value ? 'old-left' : 'new-left')
  createMergeView()
}

function exitDiffMode() {
  diffMode.value = false
  diffVersionId.value = null
  diffVersionLabel.value = ''
  diffVersionData.value = null
  destroyMergeView()
}

function navigateDiffVersion(direction: -1 | 1) {
  if (!diffVersionId.value || historyEntries.value.length === 0) return
  const idx = historyEntries.value.findIndex(e => e.full_id === diffVersionId.value)
  if (idx < 0) return
  const next = idx + direction
  if (next < 0 || next >= historyEntries.value.length) return
  enterDiffMode(historyEntries.value[next])
}

async function handleRestore() {
  if (!diffVersionData.value) return
  if (!confirm('Restore this version? You can review the changes before saving.')) return

  restoringVersion.value = true
  try {
    title.value = diffVersionData.value.title
    body.value = diffVersionData.value.body

    if (editorView) {
      editorView.dispatch({
        changes: { from: 0, to: editorView.state.doc.length, insert: diffVersionData.value.body },
      })
    }

    exitDiffMode()
    saveStatus.value = 'unsaved'
  } catch (e: any) {
    error.value = e.message || 'Restore failed'
  } finally {
    restoringVersion.value = false
  }
}

function formatTimestamp(iso: string): string {
  const date = new Date(iso)
  const now = Date.now()
  const diff = now - date.getTime()
  const mins = Math.floor(diff / 60000)
  if (mins < 1) return 'Just now'
  if (mins < 60) return `${mins}m ago`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.floor(hours / 24)
  if (days < 7) return `${days}d ago`
  return date.toLocaleDateString()
}

// --- Commit message parsing ---
function commitLabel(message: string): string {
  if (!message) return 'Untitled change'
  const colon = message.indexOf(':')
  return colon > 0 ? message.slice(0, colon).trim() : message
}

function commitTags(message: string): string[] {
  if (!message) return []
  const colon = message.indexOf(':')
  if (colon < 0) return []
  return message.slice(colon + 1).split(',').map(s => s.trim()).filter(Boolean)
}

function tagStyle(tag: string): string {
  switch (tag) {
    case 'title': return 'bg-blue-100 text-blue-600'
    case 'body': return 'bg-purple-100 text-purple-600'
    case 'tags': return 'bg-teal-100 text-teal-600'
    case 'summary': return 'bg-gray-200 text-gray-600'
    case 'publish': return 'bg-emerald-100 text-emerald-600'
    case 'unpublish': return 'bg-amber-100 text-amber-600'
    default: return 'bg-gray-100 text-gray-500'
  }
}

// --- Tags ---
function addTag() {
  const raw = tagInput.value.trim().replace(/,/g, '')
  if (raw && !tags.value.includes(raw)) {
    tags.value.push(raw)
  }
  tagInput.value = ''
}

function removeTag(index: number) {
  tags.value.splice(index, 1)
}

function handleTagKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' || e.key === ',') {
    e.preventDefault()
    addTag()
  } else if (e.key === 'Backspace' && !tagInput.value && tags.value.length) {
    tags.value.pop()
  }
}

// --- Refs ---
function addRef() {
  const raw = refInput.value.trim()
  if (raw && !refs.value.includes(raw)) {
    refs.value.push(raw)
  }
  refInput.value = ''
}

function removeRef(index: number) {
  refs.value.splice(index, 1)
}

function handleRefKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter') {
    e.preventDefault()
    addRef()
  } else if (e.key === 'Backspace' && !refInput.value && refs.value.length) {
    refs.value.pop()
  }
}

// --- Save ---
async function save() {
  if (!canSave.value) return
  if (isEditing.value && saveStatus.value === 'saved') return
  saving.value = true
  error.value = ''

  try {
    if (isEditing.value) {
      await updatePost(selectedSpace.value, selectedCategory.value, slug.value, {
        title: title.value,
        tags: tags.value,
        summary: summary.value || undefined,
        draft: draft.value,
        body: body.value,
      })
    } else {
      const result = await createPost(selectedSpace.value, selectedCategory.value, {
        title: title.value,
        tags: tags.value,
        summary: summary.value || undefined,
        draft: draft.value,
        body: body.value,
      })
      // Post created — switch to edit mode
      slug.value = result.slug
      router.replace(`/editor/${selectedSpace.value}/${selectedCategory.value}/${result.slug}`)
    }
    saveStatus.value = 'saved'

    // Update diff baseline to current (just-saved) content
    if (editorView) {
      editorView.dispatch({ effects: setBaseline.of(editorView.state.doc.toString()) })
    }

    // Refresh history if panel is open
    if (showHistory.value) loadHistory()
  } catch (e: any) {
    error.value = e.message || 'Save failed'
  } finally {
    saving.value = false
  }
}

// --- Keyboard shortcuts ---
function handleKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey

  if (mod && !e.shiftKey && e.key === 's') {
    e.preventDefault()
    save()
    return
  }

  if (mod && e.shiftKey && e.key.toLowerCase() === 'p') {
    e.preventDefault()
    showPreview.value = !showPreview.value
    return
  }

  if (mod && e.shiftKey && e.key.toLowerCase() === 'h') {
    e.preventDefault()
    if (isEditing.value) showHistory.value = !showHistory.value
    return
  }

  if (e.key === 'Escape') {
    if (diffMode.value) { exitDiffMode(); return }
    if (showPreview.value) { showPreview.value = false; return }
    if (showHistory.value) { showHistory.value = false; return }
  }
}

// --- Delete ---
async function handleDelete() {
  if (!isEditing.value) return
  if (!confirm(`Delete "${title.value}"? This cannot be undone.`)) return

  saving.value = true
  try {
    await deletePost(selectedSpace.value, selectedCategory.value, slug.value)
    router.push('/posts')
  } catch (e: any) {
    error.value = e.message || 'Delete failed'
    saving.value = false
  }
}
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">Loading post...</span>
    </div>
  </template>

  <!-- Editor -->
  <template v-else>
    <!-- Toolbar -->
    <div class="px-4 py-2 bg-white border-b border-gray-200 flex items-center gap-3 shrink-0">
      <button
        class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
        @click="router.push('/posts')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        Posts
      </button>

      <!-- Location breadcrumb -->
      <div v-if="selectedSpace" class="text-xs text-gray-400 flex items-center gap-1">
        <span class="px-1.5 py-0.5 rounded bg-gray-100 text-gray-600 font-medium">{{ selectedSpace }}</span>
        <span v-if="selectedCategory">/</span>
        <span v-if="selectedCategory" class="px-1.5 py-0.5 rounded bg-gray-100 text-gray-600 font-medium">{{ selectedCategory }}</span>
      </div>

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved'">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <span class="text-xs text-amber-500" v-else-if="saveStatus === 'unsaved'">
        Unsaved changes
      </span>

      <!-- Draft toggle -->
      <button
        class="text-xs px-2.5 py-1 rounded-full border cursor-pointer transition-colors flex items-center gap-1.5"
        :class="draft
          ? 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'
          : 'border-emerald-400 text-emerald-600 bg-emerald-50 hover:bg-emerald-100'"
        @click="draft = !draft"
      >
        <span class="inline-block w-1.5 h-1.5 rounded-full" :class="draft ? 'bg-gray-400' : 'bg-emerald-500'"></span>
        {{ draft ? 'Draft' : 'Published' }}
      </button>

      <!-- Preview toggle -->
      <button
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors"
        :class="showPreview
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="showPreview = !showPreview"
      >
        Preview
      </button>

      <!-- History toggle (edit mode only) -->
      <button
        v-if="isEditing"
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="showHistory
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="showHistory = !showHistory"
      >
        <div class="i-carbon-recently-viewed text-sm"></div>
        History
      </button>

      <!-- Delete (edit mode only) -->
      <button
        v-if="isEditing"
        class="text-xs px-2 py-1 rounded-md border border-gray-300 text-red-500 bg-white hover:bg-red-50 hover:border-red-300 cursor-pointer transition-colors"
        @click="handleDelete"
      >
        Delete
      </button>

      <!-- Save -->
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!canSave"
        @click="save"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
    </div>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
    </div>

    <!-- Frontmatter -->
    <div class="px-6 py-4 bg-white border-b border-gray-200 shrink-0">
      <!-- Title -->
      <input
        v-model="title"
        type="text"
        placeholder="Post title"
        class="w-full text-2xl font-bold text-gray-900 border-none outline-none bg-transparent p-0 placeholder-gray-300"
      >

      <!-- Location + Date row -->
      <div class="flex items-center gap-2 mt-3 flex-wrap">
        <select
          v-model="selectedSpace"
          :disabled="isEditing"
          class="px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 disabled:opacity-60 disabled:cursor-not-allowed"
        >
          <option value="">Space...</option>
          <option v-for="sb in allSpaces" :key="sb.slug" :value="sb.slug">{{ sb.name }}</option>
        </select>
        <span class="text-gray-400 text-sm">/</span>
        <select
          v-model="selectedCategory"
          :disabled="isEditing || !selectedSpace"
          class="px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 disabled:opacity-60 disabled:cursor-not-allowed"
        >
          <option value="">Category...</option>
          <option v-for="cat in categories" :key="cat.slug" :value="cat.slug">{{ cat.name }}</option>
        </select>

        <div class="ml-auto">
          <input
            v-model="date"
            type="text"
            placeholder="YYYY-MM-DD"
            pattern="\d{4}-\d{2}-\d{2}"
            class="px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 font-mono w-28"
          >
        </div>
      </div>

      <!-- Tags -->
      <div class="flex items-center flex-wrap gap-1.5 mt-3">
        <span
          v-for="(tag, i) in tags"
          :key="tag"
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
        >
          {{ tag }}
          <button
            class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
            @click="removeTag(i)"
          >&times;</button>
        </span>
        <input
          v-model="tagInput"
          type="text"
          placeholder="Add tag..."
          class="border-none outline-none bg-transparent text-sm text-gray-700 placeholder-gray-400 w-24 py-0.5"
          @keydown="handleTagKeydown"
          @blur="addTag"
        >
      </div>

      <!-- Collapsible metadata -->
      <div class="mt-3">
        <button
          class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer flex items-center gap-1 p-0"
          @click="showMetadata = !showMetadata"
        >
          <span class="transition-transform inline-block" :class="showMetadata ? 'rotate-90' : ''">&#9656;</span>
          Metadata
          <span v-if="summary || series || refs.length" class="ml-1 px-1.5 py-0.5 rounded-full bg-gray-200 text-gray-500 text-[10px]">
            {{ [summary ? 1 : 0, series ? 1 : 0, refs.length ? 1 : 0].reduce((a, b) => a + b, 0) }}
          </span>
        </button>

        <div v-if="showMetadata" class="mt-2 space-y-2.5 pl-3 border-l-2 border-gray-100">
          <!-- Summary -->
          <div>
            <label class="block text-xs text-gray-500 mb-0.5">Summary</label>
            <input
              v-model="summary"
              type="text"
              placeholder="One-line summary..."
              class="w-full px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
            >
          </div>

          <!-- Series + Episode -->
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label class="block text-xs text-gray-500 mb-0.5">Series</label>
              <input
                v-model="series"
                type="text"
                placeholder="series-slug"
                class="w-full px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 font-mono"
              >
            </div>
            <div class="w-20">
              <label class="block text-xs text-gray-500 mb-0.5">Episode</label>
              <input
                v-model.number="episode"
                type="number"
                min="1"
                placeholder="#"
                class="w-full px-2.5 py-1 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
            </div>
          </div>

          <!-- Refs -->
          <div>
            <label class="block text-xs text-gray-500 mb-0.5">References</label>
            <div class="flex items-center flex-wrap gap-1.5">
              <span
                v-for="(r, i) in refs"
                :key="r"
                class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-gray-100 text-gray-600 font-mono"
              >
                {{ r }}
                <button
                  class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
                  @click="removeRef(i)"
                >&times;</button>
              </span>
              <input
                v-model="refInput"
                type="text"
                placeholder="path/to/ref"
                class="border-none outline-none bg-transparent text-sm text-gray-700 placeholder-gray-400 w-32 py-0.5 font-mono"
                @keydown="handleRefKeydown"
                @blur="addRef"
              >
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Editor + Preview + History -->
    <div class="flex-1 flex overflow-hidden">
      <!-- Normal editor (hidden in diff mode, preserved) -->
      <div ref="editorRef" class="flex-1 overflow-hidden" v-show="!diffMode"></div>

      <!-- Diff view -->
      <div v-if="diffMode" class="flex-1 flex flex-col overflow-hidden">
        <!-- Diff banner -->
        <div class="px-4 py-2 bg-gray-800 border-b border-gray-700 flex items-center gap-2 shrink-0">
          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
            :disabled="!historyEntries.length || historyEntries.findIndex(e => e.full_id === diffVersionId) <= 0"
            @click="navigateDiffVersion(-1)"
            title="Newer version"
          >
            <div class="i-carbon-chevron-up text-sm"></div>
          </button>
          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
            :disabled="!historyEntries.length || historyEntries.findIndex(e => e.full_id === diffVersionId) >= historyEntries.length - 1"
            @click="navigateDiffVersion(1)"
            title="Older version"
          >
            <div class="i-carbon-chevron-down text-sm"></div>
          </button>

          <div class="text-sm text-gray-300 truncate flex-1">
            <span class="text-white font-medium">{{ diffVersionLabel }}</span>
          </div>

          <button
            class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 transition-colors disabled:opacity-50 cursor-pointer border-none flex items-center gap-1"
            :disabled="restoringVersion"
            @click="handleRestore"
          >
            <div v-if="restoringVersion" class="i-carbon-renew text-sm animate-spin"></div>
            {{ restoringVersion ? 'Loading...' : 'Load this version' }}
          </button>

          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors"
            @click="toggleDiffSide"
            title="Swap sides"
          >
            <div class="i-carbon-arrows-horizontal text-sm"></div>
          </button>

          <button
            class="text-gray-400 hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-700 transition-colors"
            @click="exitDiffMode"
            title="Close diff (Esc)"
          >
            <div class="i-carbon-close text-sm"></div>
          </button>
        </div>

        <!-- Side labels -->
        <div class="flex shrink-0 border-b border-gray-700">
          <div class="flex-1 px-3 py-1 text-[11px] text-gray-400 bg-gray-900 border-r border-gray-700">{{ diffOldLeft ? 'Old version' : 'Current content' }}</div>
          <div class="flex-1 px-3 py-1 text-[11px] text-gray-400 bg-gray-900">{{ diffOldLeft ? 'Current content' : 'Old version' }}</div>
        </div>

        <!-- MergeView container -->
        <div ref="mergeRef" class="flex-1 overflow-hidden"></div>
      </div>

      <!-- Preview pane (hidden in diff mode) -->
      <div
        v-if="showPreview && !diffMode"
        class="w-1/2 border-l border-gray-200 bg-white overflow-y-auto"
      >
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
          Preview
          <span v-if="previewStatus === 'compiling'" class="text-amber-500">Compiling...</span>
          <span v-else-if="previewStatus === 'error'" class="text-red-500">Error</span>
        </div>
        <div class="p-6 prose prose-sm max-w-none" v-html="previewHtml"></div>
      </div>

      <!-- History pane -->
      <div
        v-if="showHistory"
        class="w-80 border-l border-gray-200 bg-white flex flex-col shrink-0"
      >
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 shrink-0">
          Version History
        </div>

        <div v-if="historyLoading" class="flex-1 flex items-center justify-center">
          <span class="text-xs text-gray-400">Loading...</span>
        </div>

        <div v-else-if="historyEntries.length === 0" class="flex-1 flex items-center justify-center p-4">
          <span class="text-xs text-gray-400 text-center">No versions yet. Save some changes first.</span>
        </div>

        <div v-else class="flex-1 overflow-y-auto">
          <button
            v-for="entry in historyEntries"
            :key="entry.full_id"
            class="w-full text-left px-3 py-2 hover:bg-gray-50 cursor-pointer bg-transparent border-none border-b border-gray-100 transition-colors"
            :class="diffVersionId === entry.full_id
              ? 'bg-indigo-50 border-l-2 border-l-indigo-400'
              : 'border-l-2 border-l-transparent'"
            @click="enterDiffMode(entry)"
          >
            <div class="flex items-center gap-1.5">
              <div v-if="diffLoading && diffVersionId === entry.full_id" class="i-carbon-renew text-xs text-indigo-500 animate-spin shrink-0"></div>
              <div class="text-xs text-gray-700 truncate">{{ commitLabel(entry.message) }}</div>
            </div>
            <div class="flex items-center gap-1 mt-0.5 flex-wrap">
              <span class="text-[10px] text-gray-400">{{ formatTimestamp(entry.timestamp) }}</span>
              <span class="text-[10px] text-gray-300 font-mono">{{ entry.id }}</span>
              <span
                v-for="tag in commitTags(entry.message)"
                :key="tag"
                class="px-1 py-0 rounded text-[9px] font-medium"
                :class="tagStyle(tag)"
              >{{ tag }}</span>
            </div>
          </button>
        </div>
      </div>
    </div>
  </template>
</template>

<style>
.cm-mergeView {
  height: 100%;
}
.cm-mergeView .cm-editor {
  height: 100%;
}
.cm-mergeView .cm-scroller {
  overflow: auto;
}
</style>
