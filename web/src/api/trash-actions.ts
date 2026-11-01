/** Trash dispatch keeps durable document IDs separate from legacy source locations. */
import { restorePost, permanentlyDelete } from './client'
import { restorePostDocument } from './post-documents'
import type { TrashedPost } from './types'
import { request } from './http-request'
import { DeletedName } from './generated'
export const trashedPostKey = (post: TrashedPost): string => post.managedPostId
  ? `managed:${post.managedPostId}` : `legacy:${post.space}/${post.category}/${post.slug}`
export const restoreTrashedPost = (post: TrashedPost): Promise<unknown> => post.managedPostId && post.revision
  ? restorePostDocument(post.managedPostId, post.revision, post.revision)
  : restorePost(post.space, post.category, post.slug)
export function destroyTrashedPost(post: TrashedPost): Promise<unknown> {
  if (!post.managedPostId || !post.revision) return permanentlyDelete(post.space, post.category, post.slug)
  const path = [post.space, post.category, post.slug].map(encodeURIComponent).join('/')
  const query = `managedPostId=${encodeURIComponent(post.managedPostId)}&revision=${encodeURIComponent(post.revision)}`
  return request(`/trash/${path}?${query}`, { method: 'DELETE' }, DeletedName)
}
