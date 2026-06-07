import { describe, it, expect } from 'vitest'
import { deriveShell } from './useShellNav'

const ADMIN  = { value: { role: 'admin' } } as any
const READER = { value: { role: 'user' } } as any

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
    const r = deriveShell('/totally-unmapped', undefined, ADMIN)
    expect(r.view).toBe('dashboard'); expect(r.domain).toBe('manage')
  })
  it('account route: rail + page only, no domain tabs or sub-nav', () => {
    const r = deriveShell('/profile', undefined, ADMIN)
    expect(r.level).toBe('account'); expect(r.view).toBe('profile')
    expect(r.tabs).toEqual([]); expect(r.subnav).toEqual([])
  })

  // --- space level ---
  it('space route: manage always shown; write/admin gated by per-space role', () => {
    const editor = deriveShell('/s/alpha/posts', undefined, READER, { role: 'editor', can_write: true } as any)
    expect(editor.tabs.map(t => t.id)).toEqual(['write', 'manage'])   // no admin (not space-admin)
    const reader = deriveShell('/s/alpha/posts', undefined, READER, { role: 'reader', can_write: false } as any)
    expect(reader.tabs.map(t => t.id)).toEqual(['manage'])             // read-only: manage only
    const spaceAdmin = deriveShell('/s/alpha/settings', undefined, READER, { role: 'space-admin', can_write: true } as any)
    expect(spaceAdmin.tabs.map(t => t.id)).toEqual(['write', 'manage', 'admin'])
  })
  it('space view paths resolve to /s/<space>/<view>', () => {
    const r = deriveShell('/s/alpha/posts', undefined, READER, { role: 'editor', can_write: true } as any)
    const posts = r.subnav.flatMap(g => g.views).find(v => v.id === 'posts')
    expect(posts!.path).toBe('/s/alpha/posts')
    const manageTab = r.tabs.find(t => t.id === 'manage')
    expect(manageTab!.to).toBe('/s/alpha/overview')   // first manage view
  })
  it('system admin sees all space domains regardless of spacePerm', () => {
    const r = deriveShell('/s/alpha/settings', undefined, ADMIN, null)
    expect(r.tabs.map(t => t.id)).toEqual(['write', 'manage', 'admin'])
  })
  it('house behavior unchanged: admin route still resolves admin domain', () => {
    const r = deriveShell('/admin/themes', undefined, ADMIN)
    expect(r.domain).toBe('admin'); expect(r.view).toBe('themes')
    const themes = r.subnav.flatMap(g => g.views).find(v => v.id === 'themes')
    expect(themes!.path).toBe('/admin/themes')   // house path stays absolute
  })
})
