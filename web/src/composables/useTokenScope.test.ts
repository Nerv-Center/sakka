import { describe, it, expect, vi, beforeEach } from 'vitest'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(),
  getThemeAssignments: vi.fn(),
  getSettings: vi.fn(),
}))

import { listSpaces, getThemeAssignments, getSettings } from '@/api/client'
import { useTokenScope, isTokenScope } from './useTokenScope'

const mockSpaces = vi.mocked(listSpaces)
const mockAssignments = vi.mocked(getThemeAssignments)
const mockSettings = vi.mocked(getSettings)

/** The settings response: the site default and the homepage theme. */
function siteThemes(defaultTheme: string, homepage = defaultTheme) {
  mockSettings.mockResolvedValue({ config: { default_theme: defaultTheme, homepage_theme: homepage } } as unknown as Awaited<ReturnType<typeof getSettings>>)
}

// Minimal SpaceInfo for the selector (only slug/name/theme matter here).
function space(slug: string, name: string, theme: string | null) {
  return { slug, name, theme } as unknown as Awaited<ReturnType<typeof listSpaces>>[number]
}

describe('isTokenScope', () => {
  it('accepts default, homepage, and space.<slug>', () => {
    expect(isTokenScope('default')).toBe(true)
    expect(isTokenScope('homepage')).toBe(true)
    expect(isTokenScope('space.kernel')).toBe(true)
  })
  it('rejects the legacy page-type scopes and junk', () => {
    expect(isTokenScope('posts')).toBe(false)
    expect(isTokenScope('login')).toBe(false)
    expect(isTokenScope('')).toBe(false)
    expect(isTokenScope('space')).toBe(false) // needs the dot
  })
})

describe('useTokenScope', () => {
  beforeEach(() => { vi.clearAllMocks(); siteThemes('vanilla-base') })

  it('always offers All pages and starts there', async () => {
    mockSpaces.mockResolvedValue([])
    mockAssignments.mockResolvedValue([['default', 'vanilla-base']])
    const s = useTokenScope('editorial')
    expect(s.scope.value).toBe('default')
    await s.loadScopes()
    expect(s.options.value[0]).toMatchObject({ value: 'default', label: 'All pages' })
  })

  it('lists only spaces that render with this theme (explicit, or via the default)', async () => {
    // editorial is the site default (a setting, not an assignment); one space
    // overrides to terminal.
    siteThemes('editorial')
    mockAssignments.mockResolvedValue([['default', 'vanilla-base']])
    mockSpaces.mockResolvedValue([
      space('news', 'News', null),               // inherits default → editorial ✓
      space('politics', 'Politics', 'terminal'), // explicit terminal ✗
      space('food', 'Food', 'editorial'),        // explicit editorial ✓
    ])
    const s = useTokenScope('editorial')
    await s.loadScopes()
    const values = s.options.value.map(o => o.value)
    expect(values).toContain('space.news')
    expect(values).toContain('space.food')
    expect(values).not.toContain('space.politics')
  })

  // The homepage renders with the site.homepage_theme setting, resolved by the
  // server; a homepage row in theme_assignments is never read.
  it('offers Homepage only for the theme the homepage renders with', async () => {
    mockSpaces.mockResolvedValue([])
    mockAssignments.mockResolvedValue([['default', 'vanilla-base'], ['homepage', 'vanilla-base']])
    siteThemes('vanilla-base', 'editorial')

    const editorial = useTokenScope('editorial')
    await editorial.loadScopes()
    expect(editorial.options.value.some(o => o.value === 'homepage')).toBe(true)

    const vanilla = useTokenScope('vanilla-base')
    await vanilla.loadScopes()
    expect(vanilla.options.value.some(o => o.value === 'homepage')).toBe(false)
  })

  it('setScope accepts valid scopes and ignores junk / empty', () => {
    const s = useTokenScope('editorial')
    s.setScope('space.kernel')
    expect(s.scope.value).toBe('space.kernel')
    s.setScope('posts') // invalid token scope
    expect(s.scope.value).toBe('space.kernel')
    s.setScope(undefined)
    expect(s.scope.value).toBe('space.kernel')
  })
})
