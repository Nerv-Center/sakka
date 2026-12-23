import { describe, expect, it } from 'vitest'
import type { PostStatus } from '@/api/generated'
import { isDraft, postStatus, statusVariant, storedPublishAt } from './post-status'

const now = Date.parse('2026-11-19T12:00:00Z')
const serverStatus = (state: PostStatus['state']): PostStatus => ({
  state, draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: null, live: null,
})

describe('postStatus', () => {
  it('takes the state from the server status when present', () => {
    expect(postStatus({ draft: true, publish_at: null, status: serverStatus('published') }, now)).toBe('published')
  })
  it('falls back to draft and publish_at without a server status', () => {
    expect(postStatus({ draft: true, publish_at: null }, now)).toBe('draft')
    expect(postStatus({ draft: false, publish_at: '2026-11-20T00:00:00Z' }, now)).toBe('scheduled')
    expect(postStatus({ draft: false, publish_at: '2026-11-18T00:00:00Z' }, now)).toBe('published')
  })
  it('shows a publish time that is not a time as invalid without a server status', () => {
    for (const publishAt of ['2026-11-20', '2026-11-20T00:00:00', 'soon']) {
      expect(postStatus({ draft: false, publish_at: publishAt }, now), publishAt).toBe('invalidPublishAt')
    }
    expect(postStatus({ draft: true, publish_at: 'soon' }, now)).toBe('draft')
    expect(postStatus({ draft: false, publish_at: '' }, now)).toBe('published')
  })
})

describe('statusVariant', () => {
  it('shows an invalid publish time and a blocked schedule as a warning and every other state as itself', () => {
    expect(statusVariant('invalidPublishAt')).toBe('warning')
    expect(statusVariant('scheduleBlocked')).toBe('warning')
    for (const state of ['published', 'draft', 'scheduled'] as const) expect(statusVariant(state)).toBe(state)
  })
})

describe('storedPublishAt', () => {
  it('reads the server status when present, else publish_at', () => {
    const status = { ...serverStatus('invalidPublishAt'), invalidPublishAt: 'soon' }
    expect(storedPublishAt({ publish_at: 'later', status })).toBe('soon')
    expect(storedPublishAt({ publish_at: 'soon' })).toBe('soon')
  })
})

describe('isDraft', () => {
  it('counts a draft with a blocked schedule as a draft, but no post with a public version', () => {
    const post = (draft: boolean, state: PostStatus['state']) => ({ draft, publish_at: null, status: serverStatus(state) })
    expect(isDraft(post(true, 'scheduleBlocked'), now)).toBe(true)
    expect(isDraft(post(true, 'draft'), now)).toBe(true)
    expect(isDraft(post(false, 'scheduleBlocked'), now)).toBe(false)
    expect(isDraft(post(true, 'published'), now)).toBe(false)
  })
})
