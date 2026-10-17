import { getPageEditor, getPageEditorCatalog, savePageDraft, publishPageDraft, previewPageDraft, getPublication } from '@/api/page-editor'
import { getSidebar, saveSidebar, publishSidebar, previewSidebar, listSidebarTargets } from '@/api/sidebars'
import { getSettings, listAllPosts, listSpaces } from '@/api/client'
import type { EditorAdapter } from './editor-adapter'
import { toErrorMessage } from '@/utils/error'

export function pageAdapter(slug: string, sidebar: boolean): EditorAdapter {
  return {
    kind: sidebar ? 'sidebar' : 'page', slug,
    api: {
      get: sidebar ? getSidebar : getPageEditor,
      save: (slug, draft, revision) => {
        if ('targets' in draft) return saveSidebar(slug, draft, revision)
        if ('in_nav' in draft) return savePageDraft(slug, draft, revision)
        return Promise.reject(new Error('Invalid page draft'))
      },
      publish: sidebar ? publishSidebar : publishPageDraft,
      publication: getPublication,
      preview: (slug, draft, scripts, route) => {
        if ('targets' in draft && route) return previewSidebar(slug, draft, route, scripts)
        if ('in_nav' in draft) return previewPageDraft(slug, draft, scripts)
        return Promise.reject(new Error('Choose a preview target'))
      },
    },
    async catalog() {
      const [catalog, spaces, settings, inventory, targets] = await Promise.all([
        getPageEditorCatalog(), listSpaces(), getSettings(), listAllPosts().then(posts => ({ posts, error: '' }), error => ({ posts: [], error: toErrorMessage(error, 'Failed to load posts') })), sidebar ? listSidebarTargets() : Promise.resolve(undefined),
      ])
      return { catalog, spaces, defaultTheme: settings.config.default_theme ?? 'vanilla-base', posts: inventory.posts.filter(p => !p.draft && p.visibility === 'public'), postsError: inventory.error, targets }
    },
  }
}
