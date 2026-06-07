// web/src/ng/useShellNav.ts
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { Ref } from 'vue'
import { HOUSE_DOMAINS, resolveNav, type DomainDef, type GroupDef, type Nav } from './shell-nav-map'

interface UserLike { role?: string }

/** Pure derivation — unit-tested without a live router. */
export function deriveShell(path: string, atom: string | undefined, user: { value: UserLike | null }) {
  const nav: Nav = resolveNav(path, atom)
    ?? { level: 'global', domain: 'manage', view: 'dashboard', group: 'across spaces' }
  const isAdmin = user.value?.role === 'admin'
  // House domain tabs: Admin is system-admin only.
  const tabs: DomainDef[] = HOUSE_DOMAINS.filter(d => d.id !== 'admin' || isAdmin)
  const activeDomain = tabs.find(d => d.id === nav.domain) ?? tabs[0]
  const subnav: GroupDef[] = activeDomain.groups
  return { ...nav, domain: activeDomain.id, tabs, subnav }
}

export function useShellNav(user: Ref<UserLike | null>) {
  const route = useRoute()
  const router = useRouter()
  const shell = computed(() => deriveShell(route.path, route.meta.atom as string | undefined, user))
  function goView(path: string) { router.push(path) }
  function goDomain(d: DomainDef) { goView(d.groups[0].views[0].path) }
  return { shell, goView, goDomain }
}
