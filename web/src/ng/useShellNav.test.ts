import { describe, it, expect } from 'vitest'
import { deriveShell } from './useShellNav'

const ADMIN = { value: { role: 'admin' } } as any

describe('deriveShell', () => {
  it('derives domain/view from an admin route', () => {
    const r = deriveShell('/admin/themes', undefined, ADMIN)
    expect(r.domain).toBe('admin'); expect(r.view).toBe('themes'); expect(r.level).toBe('global')
  })
  it('exposes the active domain group sub-nav', () => {
    const r = deriveShell('/admin/themes', undefined, ADMIN)
    const titles = r.subnav.map(g => g.title)
    expect(titles).toContain('Appearance')
  })
  it('hides the Admin domain tab for a non-admin', () => {
    const r = deriveShell('/admin/posts', 'posts', { value: { role: 'author' } } as any)
    expect(r.tabs.find(t => t.id === 'admin')).toBeUndefined()
  })
  it('falls back to house Home when the path is unmapped', () => {
    const r = deriveShell('/profile', undefined, ADMIN)
    expect(r.view).toBe('dashboard'); expect(r.domain).toBe('manage')
  })
})
