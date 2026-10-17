import { describe, it, expect, vi } from 'vitest'
import { ref } from 'vue'
import { START_LOCATION, type RouteLocationNormalizedLoaded } from 'vue-router'
import { useEditorTabs } from './useEditorTabs'

function mockRoute(tab?: string) {
  return ref<RouteLocationNormalizedLoaded>({ ...START_LOCATION, query: tab ? { tab } : {} })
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
    const route = ref<RouteLocationNormalizedLoaded>({ ...START_LOCATION, query: { tab: ['settings', 'editor'] } })
    const { activeTab } = useEditorTabs(route, mockRouter())
    expect(activeTab.value).toBe('editor')
  })

  it('reactively updates when route query changes', async () => {
    const route = mockRoute()
    const { activeTab } = useEditorTabs(route, mockRouter())
    expect(activeTab.value).toBe('editor')

    route.value.query = { tab: 'attachments' }
    expect(activeTab.value).toBe('attachments')

    route.value.query = { tab: 'invalid' }
    expect(activeTab.value).toBe('editor')
  })
})
