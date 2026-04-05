import { ref, watch, onMounted, onBeforeUnmount, nextTick, type Ref, type ShallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import {
  getPost, listSpaces, listCategories, listTags,
  getSettings, getThemeFile,
} from '@/api/client'
import { toErrorMessage } from '@/utils/error'

type FocusMode = null | 'editor' | 'preview'

interface UseEditorLifecycleOptions {
  // Route params
  paramSpace: string | undefined
  paramCategory: string | undefined
  paramSlug: string | undefined
  // Editor state refs
  title: Ref<string>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  date: Ref<string>
  tags: Ref<string[]>
  draft: Ref<boolean>
  summary: Ref<string>
  customSlug: Ref<string>
  slugEditing: Ref<boolean>
  publishAt: Ref<string | null>
  visibility: Ref<string>
  sticky: Ref<boolean>
  license: Ref<string | null>
  cover: Ref<string | null>
  allSpaces: Ref<import('@/api/types').SpaceInfo[]>
  categories: Ref<import('@/api/types').CategoryInfo[]>
  allTags: Ref<import('@/api/types').TagInfo[]>
  isNew: Ref<boolean>
  body: Ref<string>
  // UI state
  loading: Ref<boolean>
  error: Ref<string>
  showPreview: Ref<boolean>
  previewThemeCss: Ref<string>
  toolbarRef: Ref<HTMLElement | null>
  focusMode: Ref<FocusMode>
  previewTabActive: Ref<'editor' | 'preview'>
  layoutEditMode: Ref<boolean>
  // Shared editor view
  editorView: ShallowRef<EditorView | null>
  // Callbacks
  loadPost: (post: import('@/api/types').PostFull, routeSlug: string) => void
  takeSnapshot: () => void
  scheduleAutosave: () => void
  compilePreview: () => void
  loadPreviewCache: () => Promise<void>
  cleanupPreview: () => void
  resetState: () => void
  initCM: (opts: { enabled: boolean; projectRootUri: string; space: string; category: string; slug: string }) => Promise<void>
  destroyCM: () => void
  destroyMergeView: () => void
  draftAutosave: {
    setServerHash: (title: string, body: string) => void
    loadDraft: () => void
    cleanup: () => void
  }
}

export function useEditorLifecycle(opts: UseEditorLifecycleOptions) {
  let ready = false

  onMounted(async () => {
    listTags().then(t => { opts.allTags.value = t }).catch(() => {})
    const settingsPromise = getSettings().catch(() => null)

    try {
      opts.allSpaces.value = await listSpaces()

      if (opts.selectedSpace.value) {
        opts.categories.value = await listCategories(opts.selectedSpace.value)
      }

      if (opts.paramSpace && opts.paramCategory && opts.paramSlug) {
        const post = await getPost(opts.paramSpace, opts.paramCategory, opts.paramSlug)
        opts.loadPost(post, opts.paramSlug)
        opts.draftAutosave.setServerHash(post.title, post.body)
        opts.takeSnapshot()
      }

      opts.draftAutosave.loadDraft()
      if (opts.isNew.value) opts.takeSnapshot()
    } catch (e: unknown) {
      opts.error.value = toErrorMessage(e, 'Failed to load')
    } finally {
      const settings = await settingsPromise
      opts.loading.value = false
      await nextTick()

      // Set CSS var for floating sidebar top offset (below the toolbar)
      if (opts.toolbarRef.value) {
        const bottom = opts.toolbarRef.value.getBoundingClientRect().bottom
        document.documentElement.style.setProperty('--editor-toolbar-bottom', `${bottom}px`)
      }

      await opts.initCM({
        enabled: settings?.config.editor?.tinymist_lsp ?? false,
        projectRootUri: settings?.project_root_uri ?? '',
        space: opts.paramSpace ?? '',
        category: opts.paramCategory ?? '',
        slug: opts.paramSlug ?? '',
      })
      ready = true

      // Load theme CSS for preview (non-blocking)
      const themeName = settings?.config.default_theme ?? 'vanilla-base'
      getThemeFile(themeName, 'static/style.css')
        .then(f => { opts.previewThemeCss.value = f.content })
        .catch(() => {})

      // Load cached preview from IndexedDB (instant if body matches)
      // then compile fresh if needed
      if (opts.showPreview.value) {
        await opts.loadPreviewCache()
        opts.compilePreview()
      }
    }
  })

  // When space changes, reload categories
  watch(opts.selectedSpace, async (sb) => {
    if (!sb) {
      opts.categories.value = []
      opts.selectedCategory.value = ''
      return
    }
    try {
      opts.categories.value = await listCategories(sb)
      if (!opts.categories.value.some(c => c.slug === opts.selectedCategory.value)) {
        opts.selectedCategory.value = ''
      }
    } catch {
      opts.categories.value = []
    }
  })

  onBeforeUnmount(() => {
    document.documentElement.style.removeProperty('--editor-toolbar-bottom')
    opts.layoutEditMode.value = false
    opts.destroyCM()
    opts.editorView.value = null
    opts.destroyMergeView()
    opts.cleanupPreview()
    opts.draftAutosave.cleanup()
    opts.resetState()
  })

  // Autosave on frontmatter changes
  watch([
    opts.title, opts.selectedSpace, opts.selectedCategory, opts.date,
    opts.tags, opts.draft, opts.summary, opts.customSlug, opts.slugEditing,
    opts.publishAt, opts.visibility, opts.sticky, opts.license, opts.cover,
  ], () => {
    if (ready) opts.scheduleAutosave()
  })

  // Preview toggle persistence
  watch(opts.showPreview, (on) => {
    localStorage.setItem('sakka-editor-preview', on ? '1' : '0')
    if (on) {
      opts.compilePreview()
    } else {
      opts.focusMode.value = null
      opts.previewTabActive.value = 'editor'
    }
  })
}
