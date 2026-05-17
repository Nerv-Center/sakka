import { describe, it, expect, vi } from 'vitest'
import { ref } from 'vue'
import { useEditorTabs, type EditorTab } from './useEditorTabs'

function mockRoute(tab?: string) {
  return ref({ query: tab ? { tab } : {} } as any)
}

function mockRouter() {
  return { replace: vi.fn() }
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

  it('rejects array values from multi-param URLs (?tab=a&tab=b)', () => {
    const route = ref({ query: { tab: ['settings', 'editor'] } } as any)
    const { activeTab } = useEditorTabs(route, mockRouter())
    expect(activeTab.value).toBe('editor')
  })

  it('reactively updates when route query changes', async () => {
    const route = ref({ query: {} as Record<string, any> } as any)
    const { activeTab } = useEditorTabs(route, mockRouter())
    expect(activeTab.value).toBe('editor')

    route.value = { query: { tab: 'attachments' } }
    expect(activeTab.value).toBe('attachments')

    route.value = { query: { tab: 'invalid' } }
    expect(activeTab.value).toBe('editor')
  })
})
