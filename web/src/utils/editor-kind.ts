import type { SpaceInfo } from '@/api/types'

export type EditorKind = 'blog' | 'notes' | 'wiki'

/** How the posts of a space are edited. A space that is not known yet counts as a blog. */
export function editorKindOf(slug: string, spaces: SpaceInfo[]): EditorKind {
  const type = slug ? spaces.find(space => space.slug === slug)?.space_type : undefined
  return type === 'notes' || type === 'wiki' ? type : 'blog'
}
