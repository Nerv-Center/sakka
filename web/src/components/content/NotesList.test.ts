import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry } from '@/api/types'
import Badge from '@/components/ui/Badge.vue'
import NotesList from './NotesList.vue'

enableAutoUnmount(afterEach)

function open(fields: Partial<PostEntry>) {
  const post = {
    slug: 'a', title: 'A', category: 'general', space: 'notes', date: '2026-01-01', tags: [], draft: false, summary: null,
    content_type: 'post', publish_at: null, visibility: 'public', sticky: false, parent_category: null, parent_slug: null,
    license: null, cover: null, modified: null, last_editor: null, ...fields,
  } as PostEntry
  return mount(NotesList, {
    props: { posts: [post], allTags: [], quickEditSaving: false },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
}
const badges = (fields: Partial<PostEntry>) => open(fields).findAllComponents(Badge).map(badge => [badge.props('variant'), badge.text()])

describe('NotesList state', () => {
  const status: PostEntry['status'] = { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: '2026-12-26T09:00:00Z', invalidPublishAt: null, draftSavedAt: null, live: null }

  it.each([true, false])('says that the schedule of a note is blocked (draft: %s)', (draft) => {
    expect(badges({ draft, status })).toEqual([['warning', 'Schedule blocked']])
  })

  it('marks a draft, and a published note not at all', () => {
    expect(badges({ draft: true })).toEqual([['draft', 'Draft']])
    expect(badges({})).toEqual([])
  })
})

it('offers no move and no trash for a note that is changed in part', () => {
  for (const limited of [true, false]) {
    const buttons = open({ limited_editing: limited }).findAll<HTMLButtonElement>('button[title]')
    expect(buttons.map(button => [button.attributes('title'), button.element.disabled])).toEqual([['Move', limited], ['Move to trash', limited]])
  }
})
