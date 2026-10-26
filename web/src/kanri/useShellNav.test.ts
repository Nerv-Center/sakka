import { describe, it, expect } from 'vitest'
import { deriveShell } from './useShellNav'

const ADMIN  = { value: { role: 'admin' } }
const READER = { value: { role: 'user' } }

it('exposes investigations to admins and reserves executable configuration for operators', () => {
  const views = (operator: boolean) => deriveShell('/admin/investigations', undefined, ADMIN, null, operator).tabs.flatMap(d => d.groups.flatMap(g => g.views))
  expect(views(false).some(v => v.id === 'investigations')).toBe(true)
  for (const id of ['themes', 'portal', 'layout', 'snippets', 'addons', 'git', 'media-settings', 'security', 'pages', 'library']) {
    expect(views(false).some(v => v.id === id), id).toBe(false)
    expect(views(true).some(v => v.id === id), id).toBe(true)
  }
})

it('shows owner activity only for an explicit space administrator', () => {
  const views = (role: 'reader' | 'space-admin' | null) => deriveShell('/s/a/settings', undefined, ADMIN, { role, can_read: true, can_write: true, can_customize: true, space_visibility: 'private' }).tabs.flatMap(d => d.groups.flatMap(g => g.views))
  expect(views(null).some(v => v.id === 'activity')).toBe(false)
  expect(views('reader').some(v => v.id === 'activity')).toBe(false)
  expect(views('space-admin').some(v => v.id === 'activity')).toBe(true)
})

it('does not offer private-space writes or administration to an instance admin with reader membership', () => {
  const result = deriveShell('/s/a/posts', undefined, ADMIN, { role: 'reader', can_read: true, can_write: false, can_customize: false, space_visibility: 'private' })
  expect(result.tabs.map(tab => tab.id)).toEqual(['manage'])
  expect(result.subnav.flatMap(group => group.views).some(view => view.id === 'write')).toBe(false)
})

it('keeps supporting Pages under Manage and Navigation under Customize with owner permissions', () => {
  const pages = deriveShell('/s/game/pages/stable-key', undefined, ADMIN)
  expect(pages).toMatchObject({ level: 'space', domain: 'manage', view: 'pages', space: 'game' })
  expect(pages.subnav.flatMap(group => group.views).some(view => view.id === 'pages')).toBe(true)
  const navigation = deriveShell('/s/game/navigation', undefined, ADMIN)
  expect(navigation).toMatchObject({ level: 'space', domain: 'customize', view: 'navigation' })
  const reader = deriveShell('/s/game/posts', undefined, READER, { role: 'reader', can_read: true, can_write: false, can_customize: false, space_visibility: 'public' })
  expect(reader.subnav.flatMap(group => group.views).some(view => view.id === 'pages')).toBe(false)
})

describe('deriveShell', () => {
  it('derives domain/view from an admin route', () => {
    const r = deriveShell('/admin/themes', undefined, ADMIN, null, true)
    expect(r.domain).toBe('customize'); expect(r.view).toBe('themes'); expect(r.level).toBe('global')
  })
  it('exposes the active domain group sub-nav', () => {
    const r = deriveShell('/admin/themes', undefined, ADMIN, null, true)
    expect(r.subnav.map(g => g.id)).toContain('appearance')
  })
  it('gives a non-admin no house tabs (the house console is admin-only)', () => {
    const r = deriveShell('/admin/posts', 'posts', { value: { role: 'author' } })
    expect(r.tabs).toEqual([])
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
  it('space route: Manage always shown; Customize and Settings gated by per-space role', () => {
    const editor = deriveShell('/s/alpha/posts', undefined, READER, { role: 'editor', can_read: true, can_write: true, can_customize: false, space_visibility: 'public' })
    expect(editor.tabs.map(t => t.id)).toEqual(['manage'])   // no admin (not space-admin)
    const reader = deriveShell('/s/alpha/posts', undefined, READER, { role: 'reader', can_read: true, can_write: false, can_customize: false, space_visibility: 'public' })
    expect(reader.tabs.map(t => t.id)).toEqual(['manage'])             // read-only: manage only
    const spaceAdmin = deriveShell('/s/alpha/settings', undefined, READER, { role: 'space-admin', can_read: true, can_write: true, can_customize: true, space_visibility: 'public' })
    expect(spaceAdmin.tabs.map(t => t.id)).toEqual(['manage', 'customize', 'admin'])
  })
  it('space view paths resolve to /s/<space>/<view>', () => {
    const r = deriveShell('/s/alpha/posts', undefined, READER, { role: 'editor', can_read: true, can_write: true, can_customize: false, space_visibility: 'public' })
    const posts = r.subnav.flatMap(g => g.views).find(v => v.id === 'posts')
    expect(posts!.path).toBe('/s/alpha/posts')
    const manageTab = r.tabs.find(t => t.id === 'manage')
    expect(manageTab!.to).toBe('/s/alpha/overview')   // first manage view
  })
  it('system admin sees all space domains regardless of spacePerm', () => {
    const r = deriveShell('/s/alpha/settings', undefined, ADMIN, null)
    expect(r.tabs.map(t => t.id)).toEqual(['manage', 'customize', 'admin'])
  })
  it('historical themes URL now selects Customize', () => {
    const r = deriveShell('/admin/themes', undefined, ADMIN, null, true)
    expect(r.domain).toBe('customize'); expect(r.view).toBe('themes')
    const themes = r.subnav.flatMap(g => g.views).find(v => v.id === 'themes')
    expect(themes!.path).toBe('/admin/themes')   // house path stays absolute
  })
})

describe('space writing and locked customization', () => {
  it('shows Write only to a writer, under Manage', () => {
    const views = (can_write: boolean) => deriveShell('/s/a/posts', undefined, READER,
      { role: 'reader', can_read: true, can_write, can_customize: false, space_visibility: 'public' }).subnav.flatMap(g => g.views).map(v => v.id)
    expect(views(false)).not.toContain('write')
    expect(views(true)).toContain('write')
  })
  it('keeps Customize visible to a locked space admin', () => {
    const r = deriveShell('/s/a/customize', undefined, READER,
      { role: 'space-admin', can_read: true, can_write: true, can_customize: false, space_visibility: 'public' })
    expect(r.domain).toBe('customize')
    expect(r.tabs.map(tab => tab.id)).toEqual(['manage', 'customize', 'admin'])
  })
})
