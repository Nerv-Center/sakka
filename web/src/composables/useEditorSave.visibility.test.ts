import { describe, it, expect, vi, beforeEach } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '@/i18n/locales/en.json'
import type { PostFull, UpdatePost } from '@/api/types'

vi.mock('vue-router', () => ({
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}))
vi.mock('@/api/client', () => ({
  createPost: vi.fn(),
  updatePost: vi.fn(async (_space: string, _category: string, _slug: string, data: UpdatePost) => ({ ...privatePost, draft: data.draft ?? false })),
  deletePost: vi.fn(),
}))

import { updatePost } from '@/api/client'
import PublishingBlock from '@/components/editor/PublishingBlock.vue'
import { useEditorState } from './useEditorState'
import { useEditorSave } from './useEditorSave'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

const privatePost: PostFull = {
  slug: 'members-only', title: 'Members only', date: '2026-10-01', tags: [], summary: null,
  draft: false, publish_at: null, visibility: 'private', sticky: false,
  body: 'Hello', content_type: 'post',
}

/** Load the post the way the editor page does, with its publishing panel mounted. */
function openPrivatePost() {
  const state = useEditorState()
  state.init({ space: 'blog', category: 'notes', slug: 'members-only' })
  state.loadPost(privatePost, 'members-only')
  const panel = mount(PublishingBlock, { props: { zone: 'panel' }, global: { plugins: [i18n] } })
  const editor = useEditorSave({
    title: state.title, summary: state.summary, byline: state.byline, tags: state.tags,
    body: state.body, draft: state.draft, date: state.date, versionNote: state.versionNote,
    publishAt: state.publishAt, visibility: state.visibility, sticky: state.sticky,
    parentCategory: state.parentCategory, parentSlug: state.parentSlug,
    license: state.license, cover: state.cover,
    slug: state.slug, customSlug: state.customSlug, slugEditing: state.slugEditing,
    slugManuallyEdited: state.slugManuallyEdited,
    selectedSpace: state.selectedSpace, selectedCategory: state.selectedCategory,
    effectiveSlug: state.effectiveSlug, isEditing: state.isEditing, postStatus: state.postStatus,
    blockedTime: state.blockedTime, limitedEditing: state.limitedEditing, stored: state.stored, unconfirmed: state.unconfirmed, savesItself: state.savesItself,
    isDirty: ref(false), error: ref(''),
    takeSnapshot: vi.fn(), snapshotState: vi.fn(), resetBaseline: vi.fn(),
    draftAutosave: {
      draftKey: () => 'key', setServerHash: vi.fn(), clearDraft: vi.fn(), persistDraft: () => true,
    },
    reloadHistory: vi.fn(),
  })
  return { state, panel, editor }
}

describe('a private post opened in the editor', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it.each(['saveDraft', 'publish', 'updatePublished'] as const)('stays private after %s', async action => {
    const { state, panel, editor } = openPrivatePost()
    await flushPromises()

    await editor[action]()

    expect(state.visibility.value).toBe('private')
    expect(updatePost).toHaveBeenCalledOnce()
    expect(vi.mocked(updatePost).mock.calls[0]![3].visibility).toBe('private')
    panel.unmount()
  })
})
