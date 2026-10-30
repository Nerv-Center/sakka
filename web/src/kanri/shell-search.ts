import { requiresOperator } from '@/router/operator-routes'
import type { SpaceInfo } from '@/api/types'
import { SETTINGS_MANIFEST } from '@/api/generated/settings-manifest'
import { buildInstanceIndex } from '@/settings/search-index'
import { spaceFieldDestination } from '@/settings/field-destination'
import { HOUSE_DOMAINS, spaceViewPath, type Domain, type DomainDef, type Nav } from './shell-nav-map'

export interface ShellSearchItem {
  id: string
  kind: 'page' | 'setting' | 'space'
  label: string
  location: string
  path: string
  scope: string
  domain?: Domain
  keywords?: string[]
}

interface SearchContext {
  nav: Nav & { tabs: DomainDef[] }
  isAdmin: boolean
  isOperator?: boolean
  spaces: Pick<SpaceInfo, 'slug' | 'name' | 'space_type'>[]
}

/** Only index destinations the shell exposes; never fetch extra space inventory. */
export function buildShellSearch({ nav, isAdmin, isOperator = false, spaces }: SearchContext, t: (key: string) => string): ShellSearchItem[] {
  const items: ShellSearchItem[] = []
  const instance = t('kanri.shell.hybridShell.ctxInstanceTitle')
  function addPages(domains: DomainDef[], scope: string, owner: string) {
    for (const domain of domains)
      for (const group of domain.groups)
        for (const view of group.views)
          items.push({ id: `page:${view.path}`, kind: 'page', label: t(view.labelKey),
            location: `${owner} · ${t(domain.labelKey)}`, path: view.path, scope, domain: domain.id })
  }
  if (isAdmin) {
    addPages(HOUSE_DOMAINS.map(d => ({ ...d, groups: d.groups.map(g => ({ ...g, views: g.views.filter(v => isOperator || !requiresOperator(v.path)) })) })), 'instance', instance)
    for (const entry of buildInstanceIndex(t)) {
      if (!isOperator && entry.covers.some(key => SETTINGS_MANIFEST.some(field => field.key === key && field.flags.includes('operator_only')))) continue
      const path = entry.route ?? `/admin/settings/${entry.sectionId}#${entry.id}`
      if (!isOperator && requiresOperator(path)) continue
      const pagePath = path.split('#')[0]!
      const owner = items.filter(item => item.kind === 'page' && (pagePath === item.path || pagePath.startsWith(`${item.path}/`)))
        .sort((a, b) => b.path.length - a.path.length)[0]
      items.push({ id: `setting:instance:${entry.id}`, kind: 'setting', label: entry.label,
        location: owner ? `${owner.location} · ${owner.label}` : instance,
        path, scope: 'instance', domain: owner?.domain,
        keywords: [entry.id, entry.description ?? '', ...entry.keywords ?? [], ...entry.covers] })
    }
  } else {
    items.push({ id: 'page:home', kind: 'page', label: t('kanri.shell.hybridShell.launcherHome'),
      location: instance, path: '/home', scope: 'instance', domain: 'manage' })
  }
  if (nav.level === 'space' && nav.space) {
    const space = spaces.find(space => space.slug === nav.space)
    const scope = `space:${nav.space}`
    const owner = space?.name ?? nav.space
    addPages(nav.tabs, scope, owner)
    // The manifest flags and relocation map own each field's destination.
    // can_customize is deliberately not a discovery gate: locked admins can inspect settings.
    for (const field of SETTINGS_MANIFEST.filter(field => field.scope === 'space')) {
      if (field.key === 'layout') continue // The portal editor owns layout and sections together.
      const path = spaceFieldDestination(`/s/${nav.space}/settings`, `#${field.key}`)
        ?? `/s/${nav.space}/settings#${field.key}`
      const page = items.find(item => item.kind === 'page' && item.path === path.split('#')[0])
      if (!page || (field.key === 'sections' && space?.space_type !== 'blog')) continue
      items.push({ id: `setting:${scope}:${field.key}`, kind: 'setting',
        label: field.key === 'sections' ? t('kanri.shell.hybridShell.launcherPortalSections') : t(`settings.fields.${field.key}.label`),
        location: `${page.location} · ${page.label}`, path, scope, domain: page.domain,
        keywords: field.key === 'sections' ? ['sections', 'layout'] : [field.key] })
    }
  }
  for (const space of spaces)
    items.push({ id: `space:${space.slug}`, kind: 'space', label: space.name,
      location: `/${space.slug}`, path: spaceViewPath(space.slug, 'overview'), scope: `space:${space.slug}` })
  return items
}

/** Context comes first; within it prefer label matches to descriptive matches. */
export function searchShellItems(items: ShellSearchItem[], query: string, nav: Nav): ShellSearchItem[] {
  const q = query.trim().toLocaleLowerCase()
  const words = q.split(/\s+/)
  const scope = nav.level === 'space' ? `space:${nav.space}` : nav.level === 'global' ? 'instance' : 'account'
  const contextRank = (item: ShellSearchItem) => item.scope === scope ? (item.domain === nav.domain ? 0 : 1) : 2
  const matchRank = (item: ShellSearchItem) => {
    const label = item.label.toLocaleLowerCase()
    return label === q ? 0 : label.startsWith(q) ? 1 : words.every(word => label.includes(word)) ? 2 : 3
  }
  return items.filter(item => {
    if (!q) return item.kind !== 'setting'
    const text = [item.label, item.location, ...item.keywords ?? []].join(' ').toLocaleLowerCase()
    return words.every(word => text.includes(word))
  }).sort((a, b) => contextRank(a) - contextRank(b) || matchRank(a) - matchRank(b))
}
