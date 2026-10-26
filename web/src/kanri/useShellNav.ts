// web/src/kanri/useShellNav.ts
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { Ref } from 'vue'
import {
  HOUSE_DOMAINS, SPACE_DOMAINS, resolveNav, spaceViewPath,
  type DomainDef, type GroupDef, type ViewDef, type Nav,
} from './shell-nav-map'
import { getMySpacePermission } from '@/api/client'
import type { MySpacePermission } from '@/api/client'
import { useOperator } from '@/composables/useOperator'
import { requiresOperator } from '@/router/operator-routes'

interface UserLike { role?: string }

// A domain tab enriched with the concrete navigation target for that tab.
export type TabDef = DomainDef & { to: string }

// A view with its path already resolved to a concrete route (absolute URL).
export type ResolvedViewDef = ViewDef & { path: string }

// A group whose views have resolved paths.
export type ResolvedGroupDef = Omit<GroupDef, 'views'> & { views: ResolvedViewDef[] }

/** Pure derivation — unit-tested without a live router. */
export function deriveShell(
  path: string,
  atom: string | undefined,
  user: { value: UserLike | null },
  spacePerm: MySpacePermission | null = null,
  operator = false,
) {
  const nav: Nav = resolveNav(path, atom)
    ?? { level: 'global', domain: 'manage', view: 'dashboard', group: 'across spaces' }
  const isAdmin = user.value?.role === 'admin'

  // Account pages (profile, MFA): rail + page only, no domain tabs or sub-nav.
  if (nav.level === 'account') {
    return { ...nav, tabs: [] as TabDef[], subnav: [] as ResolvedGroupDef[] }
  }

  let tabs: TabDef[]
  let activeDomain: TabDef
  let subnav: ResolvedGroupDef[]

  if (nav.level === 'space') {
    // Space level: filter SPACE_DOMAINS by per-space role, resolve ALL view
    // paths so that jumpItems (which iterates every tab's views) never sees
    // the sentinel '' path from SPACE_DOMAINS.
    const space = nav.space!
    const instanceAuthority = isAdmin && spacePerm?.space_visibility !== 'private'
    const rawTabs = SPACE_DOMAINS.filter(d => {
      if (d.id === 'customize' || d.id === 'admin') return spacePerm?.role === 'space-admin' || instanceAuthority
      // 'manage' — always visible (backend enforces writes; any reader can navigate)
      return true
    })
    // Build resolved copies of every tab — groups and views with real paths.
    // We must NOT mutate the shared SPACE_DOMAINS constant.
    const resolvedTabs = rawTabs.map(d => {
      const resolvedGroups = d.groups.map(g => ({
        ...g,
        views: g.views
          .filter(v => v.id !== 'activity' || spacePerm?.role === 'space-admin')
          .filter(v => v.id !== 'write' || spacePerm?.can_write || instanceAuthority)
          .filter(v => v.id !== 'pages' || spacePerm?.role === 'space-admin' || instanceAuthority)
          .map(v => ({ ...v, path: spaceViewPath(space, v.id) })),
      }))
      const firstPath = resolvedGroups[0]!.views[0]!.path
      return { ...d, groups: resolvedGroups, to: firstPath }
    })
    tabs = resolvedTabs
    activeDomain = (tabs.find(d => d.id === nav.domain) ?? tabs[0])!
    subnav = activeDomain.groups.map(g => ({
      ...g,
      views: g.views.map(v => ({ ...v })),  // paths already resolved above
    }))
  } else {
    // House level (global): every house domain's views live under /admin/*,
    // which is admin-only. So a non-admin has NO house tabs — their house is
    // the /home surface + the rail (rooms + account). Admins get the console.
    const rawTabs = isAdmin ? HOUSE_DOMAINS.map(d => ({ ...d, groups: d.groups.map(g => ({ ...g, views: g.views.filter(v => operator || !requiresOperator(v.path)) })).filter(g => g.views.length) })).filter(d => d.groups.length) : []
    if (!rawTabs.length) {
      return { ...nav, tabs: [] as TabDef[], subnav: [] as ResolvedGroupDef[] }
    }
    tabs = rawTabs.map(d => ({ ...d, to: d.groups[0]!.views[0]!.path }))
    activeDomain = (tabs.find(d => d.id === nav.domain) ?? tabs[0])!
    subnav = activeDomain.groups.map(g => ({
      ...g,
      views: g.views.map(v => ({ ...v })),  // path is already absolute, pass through
    }))
  }

  return { ...nav, domain: activeDomain.id, tabs, subnav }
}

export function useShellNav(user: Ref<UserLike | null>) {
  const route = useRoute()
  const router = useRouter()
  const { isOperator } = useOperator()

  const spacePerm = ref<MySpacePermission | null>(null)

  // Reactively fetch per-space permission when the active space changes.
  // The sequence counter guards against fast slug changes (A→B before the
  // A fetch resolves), so only the result for the most-recent space wins.
  let permSeq = 0
  watch(
    () => resolveNav(route.path, route.meta.atom as string | undefined)?.space,
    async (space) => {
      const seq = ++permSeq
      const next = space ? await getMySpacePermission(space).catch(() => null) : null
      if (seq === permSeq) spacePerm.value = next
    },
    { immediate: true },
  )

  const shell = computed(() =>
    deriveShell(route.path, route.meta.atom as string | undefined, user, spacePerm.value, isOperator.value),
  )

  function goView(path: string) { router.push(path) }
  function goDomain(d: TabDef) { router.push(d.to) }

  return { shell, spacePerm, goView, goDomain }
}
