import { computed, type Ref } from 'vue'
import type { RouteLocationNormalizedLoaded, Router } from 'vue-router'

export type EditorTab = 'editor' | 'attachments' | 'versions' | 'settings'

const VALID_TABS: readonly EditorTab[] = ['editor', 'attachments', 'versions', 'settings']

function isValidTab(value: unknown): value is EditorTab {
  // Cast to readonly string[] for .includes() since TypeScript doesn't widen readonly EditorTab[] to readonly string[]
  return typeof value === 'string' && (VALID_TABS as readonly string[]).includes(value)
}

export function useEditorTabs(
  route: Ref<RouteLocationNormalizedLoaded> | RouteLocationNormalizedLoaded,
  router: Pick<Router, 'replace'>,
) {
  const _route = 'value' in route ? route : { value: route }

  const activeTab = computed<EditorTab>(() => {
    const raw = _route.value.query.tab
    return isValidTab(raw) ? raw : 'editor'
  })

  function setTab(tab: EditorTab) {
    // Editor is the default — strip the param when selected
    const query = tab === 'editor' ? {} : { tab }
    router.replace({ query })
  }

  return { activeTab, setTab, VALID_TABS }
}
