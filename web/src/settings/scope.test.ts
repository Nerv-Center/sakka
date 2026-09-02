import { describe, it, expect, vi } from 'vitest'
vi.mock('@/api/client', () => ({
  patchInstanceSettings: vi.fn(async (p) => ({ values: p, restart_required: [] })),
  patchUserSettings: vi.fn(async (p) => ({ values: p, restart_required: [] })),
  patchSpaceSettings: vi.fn(async (_s, p) => ({ values: p, restart_required: [] })),
}))
import { patchInstanceSettings, patchUserSettings, patchSpaceSettings } from '@/api/client'
import { INSTANCE_SCOPE, USER_SCOPE, spaceScope, patchForScope } from './scope'

describe('patchForScope', () => {
  it('routes instance', async () => {
    await patchForScope(INSTANCE_SCOPE, { 'site.title': 'x' })
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.title': 'x' })
  })
  it('routes user', async () => {
    await patchForScope(USER_SCOPE, { 'editor.font_size': 14 })
    expect(patchUserSettings).toHaveBeenCalledWith({ 'editor.font_size': 14 })
  })
  it('routes space with the slug', async () => {
    await patchForScope(spaceScope('tech'), { theme: null })
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { theme: null })
  })
})
