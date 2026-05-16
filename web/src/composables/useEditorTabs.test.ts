import { describe, it, expect, vi, beforeEach } from 'vitest'
import { ref } from 'vue'
import { useEditorTabs, type EditorTab } from './useEditorTabs'

function mockRoute(tab?: string) {
  return ref({ query: tab ? { tab } : {} } as any)
}

function mockRouter() {
  return { push: vi.fn(), replace: vi.fn() }
}

describe('useEditorTabs', () => {
  it('defaults to "editor" when no query param', () => {
    const { activeTab } = useEditorTabs(mockRoute(), mockRouter())
    expect(activeTab.value).toBe('editor')
  })

  it('reads tab from URL query', () => {
    const { activeTab } = useEditorTabs(mockRoute('settings'), mockRouter())
    expect(activeTab.value).toBe('settings')
  })

  it('rejects unknown tab values and falls back to "editor"', () => {
    const { activeTab } = useEditorTabs(mockRoute('garbage'), mockRouter())
    expect(activeTab.value).toBe('editor')
  })

  it('setTab calls router.replace with the new query', () => {
    const router = mockRouter()
    const { setTab } = useEditorTabs(mockRoute(), router)
    setTab('versions')
    expect(router.replace).toHaveBeenCalledWith({ query: { tab: 'versions' } })
  })

  it('setTab("editor") strips the tab param entirely (default state)', () => {
    const router = mockRouter()
    const { setTab } = useEditorTabs(mockRoute('settings'), router)
    setTab('editor')
    expect(router.replace).toHaveBeenCalledWith({ query: {} })
  })
})
