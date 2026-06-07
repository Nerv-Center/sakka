// web/src/ng/useShellNav.ts
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { Ref } from 'vue'
import {
  HOUSE_DOMAINS, SPACE_DOMAINS, resolveNav, spaceViewPath,
  type DomainDef, type GroupDef, type ViewDef, type Nav,
} from './shell-nav-map'
import { getMySpacePermission } from '@/api/client'
import type { MySpacePermission } from '@/api/client'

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
) {
  const nav: Nav = resolveNav(path, atom)
    ?? { level: 'global', domain: 'manage', view: 'dashboard', group: 'across spaces' }
  const isAdmin = user.value?.role === 'admin'

  let tabs: TabDef[]
  let activeDomain: TabDef
  let subnav: ResolvedGroupDef[]

  if (nav.level === 'space') {
    // Space level: filter SPACE_DOMAINS by per-space role, resolve view paths.
    const space = nav.space!
    const rawTabs = SPACE_DOMAINS.filter(d => {
      if (d.id === 'write')  return spacePerm?.can_write || isAdmin
      if (d.id === 'admin')  return spacePerm?.role === 'space-admin' || isAdmin
      // 'manage' — always visible (backend enforces writes; any reader can navigate)
      return true
    })
    tabs = rawTabs.map(d => {
      const firstPath = spaceViewPath(space, d.groups[0].views[0].id)
      return { ...d, to: firstPath }
    })
    activeDomain = tabs.find(d => d.id === nav.domain) ?? tabs[0]
    subnav = activeDomain.groups.map(g => ({
      ...g,
      views: g.views.map(v => ({ ...v, path: spaceViewPath(space, v.id) })),
    }))
  } else {
    // House level (global): same filtering as before, paths already absolute.
    const rawTabs = HOUSE_DOMAINS.filter(d => d.id !== 'admin' || isAdmin)
    tabs = rawTabs.map(d => ({ ...d, to: d.groups[0].views[0].path }))
    activeDomain = tabs.find(d => d.id === nav.domain) ?? tabs[0]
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

  const spacePerm = ref<MySpacePermission | null>(null)

  // Reactively fetch per-space permission when the active space changes.
  watch(
    () => resolveNav(route.path, route.meta.atom as string | undefined)?.space,
    async (space) => {
      spacePerm.value = space
        ? await getMySpacePermission(space).catch(() => null)
        : null
    },
    { immediate: true },
  )

  const shell = computed(() =>
    deriveShell(route.path, route.meta.atom as string | undefined, user, spacePerm.value),
  )

  function goView(path: string) { router.push(path) }
  function goDomain(d: TabDef) { router.push(d.to) }

  return { shell, spacePerm, goView, goDomain }
}
