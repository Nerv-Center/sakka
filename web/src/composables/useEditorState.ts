import { ref, computed, effectScope, shallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import type { PostStatus } from '@/api/generated'
import type { EditorForm } from '@/editor/editor-form'
import type { SpaceInfo, CategoryInfo, TagInfo, PostFull, SiteConfig } from '@/api/types'
import { editorKindOf } from '@/utils/editor-kind'
import { postStatus as postStateOf, type PostState } from '@/utils/post-status'
import { usePublicationClock } from './usePublicationClock'

export type StoredState = Pick<EditorForm, 'draft' | 'publishAt' | 'visibility'>
/** The states of a post in the editor. A blocked schedule is told apart by `scheduleBlocked`. */
export type EditorPostStatus = Exclude<PostState, 'scheduleBlocked'>

// Module-level singleton state (same pattern as useLocale)
const postId = ref<number | null>(null)
const title = ref('')
const summary = ref('')
const byline = ref('')
const tags = ref<string[]>([])
const selectedSpace = ref('')
const selectedCategory = ref('')
const customSlug = ref('')
const slugManuallyEdited = ref(false)
const slugEditing = ref(false)
const slug = ref('')
const date = ref('')
const draft = ref(true)
const body = ref('')
const versionNote = ref('')
const publishAt = ref<string | null>(null)
/** The stored publish time that does not publish the post, or null. */
const blockedTime = ref<string | null>(null)
/** Draft state, publish time and visibility as this editor loaded or last saved them, or null for a new post. */
const stored = ref<StoredState | null>(null)
/** What the form had in each save since then that got no answer. */
const unconfirmed = ref<StoredState[]>([])
/** Whether the user may change only the title, the text, the publish time and the draft state. */
const limitedEditing = ref(false)
const visibility = ref('public')
const sticky = ref(false)
const parentCategory = ref<string | null>(null)
const parentSlug = ref<string | null>(null)
const license = ref<string | null>(null)
const cover = ref<string | null>(null)

// Reference data (loaded by usePostEditor, consumed by blocks)
const allSpaces = ref<SpaceInfo[]>([])
const categories = ref<CategoryInfo[]>([])
const allTags = ref<TagInfo[]>([])
const siteConfig = ref<SiteConfig | null>(null)

// CodeMirror editor instance (set by usePostEditor, read by blocks like LibraryBlock)
const editorView = shallowRef<EditorView | null>(null)

const isNew = ref(true)
const isEditing = computed(() => !!slug.value)

/** Whether the space holds notes or wiki pages, which save without a button. */
function savesItself(): boolean {
  return editorKindOf(selectedSpace.value, allSpaces.value) !== 'blog'
}

/** Moves on at the stored publish time and at the one in the form. It lives as long as the state above. */
const publicationNow = effectScope(true).run(() => usePublicationClock(() => [
  { draft: draft.value, publish_at: publishAt.value },
  ...(stored.value === null ? [] : [{ draft: stored.value.draft, publish_at: stored.value.publishAt }]),
]))!

function stateOf(post: Omit<StoredState, 'visibility'>): EditorPostStatus {
  return postStateOf({ draft: post.draft, publish_at: post.publishAt }, Math.max(publicationNow.value, Date.now())) as EditorPostStatus
}

/** Whether readers see the post now, as the server has it. A stored time that cannot be read hides it too. */
function isPublic(): boolean {
  return stored.value !== null && blockedTime.value === null && stateOf(stored.value) === 'published'
}

const postStatus = computed<EditorPostStatus>(() => stateOf({ draft: draft.value, publishAt: publishAt.value }))

/** Whether the schedule is blocked: true until the form has another time, or none, which an administrator cannot save. */
const scheduleBlocked = computed(() => blockedTime.value !== null &&
  (publishAt.value === blockedTime.value || (!publishAt.value && limitedEditing.value)))

/** The state of a post that its stored publish time hides from readers now, or null for every other post. */
const publishTime = computed<PostStatus | null>(() => {
  const scheduled = stored.value !== null && stateOf(stored.value) === 'scheduled'
  if (blockedTime.value === null && !scheduled) return null
  return {
    state: blockedTime.value === null ? 'scheduled' : 'scheduleBlocked', scheduledFor: blockedTime.value ?? stored.value!.publishAt,
    invalidPublishAt: null, draftDiffers: false, liveChanged: false, draftSavedAt: null, live: null,
  }
})

// Slug helpers
function clientSlugify(s: string): string {
  return s.toLowerCase()
    .normalize('NFD').replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .replace(/-{2,}/g, '-')
}

/** The slug of the post, or the one a new post is to get. What an open rename field has is not a slug yet. */
const effectiveSlug = computed(() => {
  if (isEditing.value) return slug.value
  return slugManuallyEdited.value ? customSlug.value : clientSlugify(title.value ?? '')
})

export function useEditorState() {
  /** Reset every field, then initialize from route params. */
  function init(params: { space?: string; category?: string; slug?: string }) {
    reset()
    selectedSpace.value = params.space ?? ''
    selectedCategory.value = params.category ?? ''
    slug.value = params.slug ?? ''
    isNew.value = !params.slug
    date.value = new Date().toISOString().slice(0, 10)
  }

  /** Populate from an API-loaded post. */
  function loadPost(post: PostFull, routeSlug: string) {
    postId.value = (post as PostFull & { id?: number }).id ?? null
    title.value = post.title
    date.value = post.date
    tags.value = [...post.tags]
    draft.value = post.draft
    summary.value = post.summary ?? ''
    byline.value = post.byline ?? ''
    body.value = post.body
    slug.value = routeSlug
    publishAt.value = post.publish_at ?? null
    blockedTime.value = post.schedule_blocked ? publishAt.value : null
    limitedEditing.value = post.limited_editing === true
    visibility.value = post.visibility ?? 'public'
    stored.value = { draft: post.draft, publishAt: publishAt.value, visibility: visibility.value }
    unconfirmed.value = []
    sticky.value = post.sticky ?? false
    parentCategory.value = post.parent_category ?? null
    parentSlug.value = post.parent_slug ?? null
    license.value = post.license ?? null
    cover.value = post.cover ?? null
  }

  /** Clear all state. Call on unmount or before re-init. */
  function reset() {
    postId.value = null
    title.value = ''
    summary.value = ''
    byline.value = ''
    tags.value = []
    selectedSpace.value = ''
    selectedCategory.value = ''
    customSlug.value = ''
    slugManuallyEdited.value = false
    slugEditing.value = false
    slug.value = ''
    date.value = ''
    draft.value = true
    body.value = ''
    versionNote.value = ''
    publishAt.value = null
    blockedTime.value = null
    stored.value = null
    unconfirmed.value = []
    limitedEditing.value = false
    visibility.value = 'public'
    sticky.value = false
    parentCategory.value = null
    parentSlug.value = null
    license.value = null
    cover.value = null
    allSpaces.value = []
    categories.value = []
    allTags.value = []
    isNew.value = true
  }

  return {
    // Post identity (null for new posts or when API doesn't surface id)
    postId,
    // Form state
    title, summary, byline, tags, selectedSpace, selectedCategory,
    customSlug, slugManuallyEdited, slugEditing, slug, date,
    draft, body, versionNote, publishAt, blockedTime, stored, unconfirmed, limitedEditing, visibility, sticky, parentCategory, parentSlug, license, cover,
    // Reference data
    allSpaces, categories, allTags, siteConfig,
    // Editor instance (for blocks that need to manipulate the document)
    editorView,
    // Computed
    isNew, isEditing, effectiveSlug, postStatus, scheduleBlocked, publishTime,
    // Methods
    clientSlugify, init, loadPost, reset, isPublic, savesItself,
  }
}
