import { describe, expect, it } from 'vitest'
import type { PostStatus } from '@/api/generated'
import { postStatus } from './post-status'

const now = Date.parse('2026-11-19T12:00:00Z')
const serverStatus = (state: PostStatus['state']): PostStatus => ({
  state, draftDiffers: false, liveChanged: false, scheduledFor: null, draftSavedAt: null, live: null,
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
})
