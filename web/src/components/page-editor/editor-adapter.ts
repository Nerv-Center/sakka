import type { EditorApi } from '@/composables/usePageEditor'
import type { HomePortalDraft, PageDraft, PageEditorCatalog, PostEntry, SpaceInfo, SpacePortalDraft, SpacePageDraft } from '@/api/generated'
import type { SidebarDraft, SidebarTargetChoice, SidebarPreviewRoute } from '@/api/sidebars'

export type EditorDraft = PageDraft | SidebarDraft | SpacePortalDraft | SpacePageDraft | HomePortalDraft
export type EditorSpace = Pick<SpaceInfo, 'slug' | 'name'> & Partial<Pick<SpaceInfo, 'theme'>>
export interface EditorAdapter {
  kind: 'page' | 'sidebar' | 'space' | 'space-page' | 'home'
  slug: string
  owner?: EditorSpace
  backPath?: string
  api: Omit<EditorApi<EditorDraft>, 'preview'> & {
    preview: (slug: string, draft: EditorDraft, scripts: boolean, route?: SidebarPreviewRoute) => Promise<{ token: string }>
  }
  catalog: () => Promise<{ catalog: PageEditorCatalog; spaces: EditorSpace[]; posts: PostEntry[]; postsError?: string; defaultTheme: string; targets?: SidebarTargetChoice[] }>
}
