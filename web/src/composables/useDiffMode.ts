import { ref, computed, nextTick, type Ref } from 'vue'
import { EditorState } from '@codemirror/state'
import { EditorView, lineNumbers } from '@codemirror/view'
import { markdown } from '@codemirror/lang-markdown'
import { oneDark } from '@codemirror/theme-one-dark'
import { MergeView } from '@codemirror/merge'
import { getPostVersion } from '@/api/client'
import type { VersionEntry, VersionContent } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import { STORAGE_KEYS } from '@/utils/storage-keys'

interface DiffFields {
  body: Ref<string>
  slug: Ref<string>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  error: Ref<string>
  title: Ref<string>
  editorView: Ref<import('@codemirror/view').EditorView | null>
  historyEntries: Ref<VersionEntry[]>
  formatTimestamp: (iso: string) => string
}

export function useDiffMode(fields: DiffFields) {
  const diffMode = ref(false)
  const diffVersionId = ref<string | null>(null)
  const diffVersionLabel = ref('')
  const diffVersionData = ref<VersionContent | null>(null)
  const diffLoading = ref(false)
  const restoringVersion = ref(false)
  const diffOldLeft = ref(localStorage.getItem(STORAGE_KEYS.DIFF_SIDE) !== 'new-left')
  const mergeRef = ref<HTMLElement | null>(null)
  let mergeView: MergeView | null = null

  function commitLabel(message: string): string {
    if (!message) return 'Untitled change'
    const colon = message.indexOf(':')
    return colon > 0 ? message.slice(0, colon).trim() : message
  }

  function destroyMergeView() {
    if (mergeView) {
      mergeView.destroy()
      mergeView = null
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
    const newDoc = fields.body.value
    const leftDoc = diffOldLeft.value ? oldDoc : newDoc
    const rightDoc = diffOldLeft.value ? newDoc : oldDoc

    mergeView = new MergeView({
      a: { doc: leftDoc, extensions: sharedExtensions },
      b: { doc: rightDoc, extensions: sharedExtensions },
      parent: mergeRef.value,
      highlightChanges: true,
      gutter: true,
    })
  }

  async function enterDiffMode(entry: VersionEntry) {
    if (diffMode.value && diffVersionId.value === entry.full_id) {
      exitDiffMode()
      return
    }

    const wasInDiffMode = diffMode.value
    diffLoading.value = true
    diffVersionId.value = entry.full_id
    diffVersionLabel.value = `${commitLabel(entry.message)} — ${fields.formatTimestamp(entry.timestamp)}`

    try {
      const version = await getPostVersion(
        entry.full_id,
        fields.selectedSpace.value,
        fields.selectedCategory.value,
        fields.slug.value,
      )
      diffVersionData.value = version

      if (!wasInDiffMode) {
        diffMode.value = true
      }

      await nextTick()
      createMergeView()
    } catch (e: unknown) {
      fields.error.value = toErrorMessage(e, 'Could not load version. Reload the page to try again.')
      if (!wasInDiffMode) {
        diffVersionId.value = null
        diffVersionLabel.value = ''
      }
    } finally {
      diffLoading.value = false
    }
  }

  function exitDiffMode() {
    diffMode.value = false
    diffVersionId.value = null
    diffVersionLabel.value = ''
    diffVersionData.value = null
    destroyMergeView()
  }

  function toggleDiffSide() {
    diffOldLeft.value = !diffOldLeft.value
    localStorage.setItem(STORAGE_KEYS.DIFF_SIDE, diffOldLeft.value ? 'old-left' : 'new-left')
    createMergeView()
  }

  function navigateDiffVersion(direction: -1 | 1) {
    if (!diffVersionId.value || fields.historyEntries.value.length === 0) return
    const idx = fields.historyEntries.value.findIndex(e => e.full_id === diffVersionId.value)
    if (idx < 0) return
    const next = idx + direction
    if (next < 0 || next >= fields.historyEntries.value.length) return
    const nextEntry = fields.historyEntries.value[next]
    if (!nextEntry) return
    enterDiffMode(nextEntry)
  }

  async function handleRestore() {
    if (!diffVersionData.value) return
    if (!confirm('Restore this version? You can review the changes before saving.')) return

    restoringVersion.value = true
    try {
      fields.title.value = diffVersionData.value.title
      fields.body.value = diffVersionData.value.body

      if (fields.editorView.value) {
        fields.editorView.value.dispatch({
          changes: { from: 0, to: fields.editorView.value.state.doc.length, insert: diffVersionData.value.body },
        })
      }

      exitDiffMode()
    } catch (e: unknown) {
      fields.error.value = toErrorMessage(e, 'Restore failed')
    } finally {
      restoringVersion.value = false
    }
  }

  const diffCanGoNewer = computed(() => {
    if (!diffVersionId.value || !fields.historyEntries.value.length) return false
    return fields.historyEntries.value.findIndex(e => e.full_id === diffVersionId.value) > 0
  })

  const diffCanGoOlder = computed(() => {
    if (!diffVersionId.value || !fields.historyEntries.value.length) return false
    return fields.historyEntries.value.findIndex(e => e.full_id === diffVersionId.value) < fields.historyEntries.value.length - 1
  })

  return {
    diffMode,
    diffVersionId,
    diffVersionLabel,
    diffLoading,
    restoringVersion,
    diffOldLeft,
    mergeRef,
    diffCanGoNewer,
    diffCanGoOlder,
    enterDiffMode,
    exitDiffMode,
    toggleDiffSide,
    navigateDiffVersion,
    handleRestore,
    destroyMergeView,
  }
}
