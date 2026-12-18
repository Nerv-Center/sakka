// web/src/kanri/shell-nav-map.ts
//
// Single source of nav truth for the scope-primary shell. Maps a route to
// (level, domain, view, group) and declares the domain/group/view structure
// the rail + tabs + sub-nav render from. Pure data — no Vue. Labels and group
// titles are locale keys (kanri.shell.nav.*); components translate them.

export type Level = 'global' | 'space' | 'account'
export type Domain = 'manage' | 'customize' | 'admin'

export interface ViewDef { id: string; labelKey: string; icon: string; path: string }
export interface GroupDef { id: string; titleKey: string; views: ViewDef[] }
export interface DomainDef { id: Domain; labelKey: string; icon: string; groups: GroupDef[] }

// Scope selects the owner; these areas select the kind of work.
// Keep historical URLs and the internal admin ID for compatibility.
export const HOUSE_DOMAINS: DomainDef[] = [
  { id: 'manage', labelKey: 'kanri.shell.nav.areas.manage', icon: 'i-carbon-grid', groups: [
    { id: 'across spaces', titleKey: 'kanri.shell.nav.groups.acrossSpaces', views: [
      { id: 'dashboard', labelKey: 'kanri.shell.nav.views.home',     icon: 'i-carbon-dashboard',      path: '/admin/dashboard' },
      { id: 'posts',     labelKey: 'kanri.shell.nav.views.posts',    icon: 'i-carbon-document',       path: '/admin/posts' },
      { id: 'media',     labelKey: 'kanri.shell.nav.views.media',    icon: 'i-carbon-image',          path: '/admin/media' },
      { id: 'baitai',    labelKey: 'kanri.shell.nav.views.encoding', icon: 'i-carbon-task',           path: '/admin/baitai' },
      { id: 'library',   labelKey: 'kanri.shell.nav.views.library',  icon: 'i-carbon-catalog',        path: '/admin/library' },
      { id: 'spaces',    labelKey: 'kanri.shell.nav.views.spaces',   icon: 'i-carbon-categories',     path: '/admin/spaces' },
      { id: 'trash',     labelKey: 'kanri.shell.nav.views.trash',    icon: 'i-carbon-trash-can',      path: '/admin/trash' },
      { id: 'pages',     labelKey: 'kanri.shell.nav.views.pages',    icon: 'i-carbon-document-blank', path: '/admin/pages' },
    ] },
  ] },
  { id: 'customize', labelKey: 'kanri.shell.nav.areas.customize', icon: 'i-carbon-paint-brush', groups: [
    { id: 'appearance', titleKey: 'kanri.shell.nav.groups.appearance', views: [
      { id: 'identity',   labelKey: 'kanri.shell.nav.views.identityLanguage', icon: 'i-carbon-identification', path: '/admin/settings/identity' },
      { id: 'appearance', labelKey: 'kanri.shell.nav.views.appearance',       icon: 'i-carbon-color-palette',  path: '/admin/settings/appearance' },
      { id: 'branding',   labelKey: 'kanri.shell.nav.views.branding',         icon: 'i-carbon-star',           path: '/admin/settings/branding' },
      { id: 'themes',     labelKey: 'kanri.shell.nav.views.themes',           icon: 'i-carbon-paint-brush',    path: '/admin/themes' },
      { id: 'portal',     labelKey: 'kanri.shell.nav.views.portal',           icon: 'i-carbon-home',           path: '/admin/portal' },
      { id: 'layout',     labelKey: 'kanri.shell.nav.views.layout',           icon: 'i-carbon-grid',           path: '/admin/layout' },
      { id: 'snippets',   labelKey: 'kanri.shell.nav.views.snippets',         icon: 'i-carbon-terminal',       path: '/admin/snippets' },
      { id: 'addons',     labelKey: 'kanri.shell.nav.views.addons',           icon: 'i-carbon-plug',           path: '/admin/addons' },
    ] },
  ] },
  { id: 'admin', labelKey: 'kanri.shell.nav.areas.settings', icon: 'i-carbon-settings', groups: [
    { id: 'configuration', titleKey: 'kanri.shell.nav.groups.configuration', views: [
      { id: 'general',      labelKey: 'kanri.shell.nav.views.general',      icon: 'i-carbon-settings', path: '/admin/settings/general' },
      { id: 'content',      labelKey: 'kanri.shell.nav.views.publishing',   icon: 'i-carbon-document', path: '/admin/settings/content' },
      { id: 'tag-lists',    labelKey: 'tagLists.nav.tagLists',              icon: 'i-carbon-tag-group', path: '/admin/settings/tag-lists' },
      { id: 'integrations', labelKey: 'kanri.shell.nav.views.integrations', icon: 'i-carbon-api',      path: '/admin/settings/integrations' },
    ] },
    { id: 'access', titleKey: 'kanri.shell.nav.groups.access', views: [
      { id: 'users',             labelKey: 'kanri.shell.nav.views.users',            icon: 'i-carbon-user-multiple', path: '/admin/users' },
      { id: 'invitations',       labelKey: 'kanri.shell.nav.views.invitations',      icon: 'i-carbon-send-alt',      path: '/admin/invitations' },
      { id: 'space-permissions', labelKey: 'kanri.shell.nav.views.spacePermissions', icon: 'i-carbon-unlocked',      path: '/admin/settings/space-permissions' },
    ] },
    { id: 'security', titleKey: 'kanri.shell.nav.groups.security', views: [
      { id: 'security',       labelKey: 'kanri.shell.nav.views.authentication', icon: 'i-carbon-locked',   path: '/admin/settings/security' },
      { id: 'bot-protection', labelKey: 'kanri.shell.nav.views.botProtection',  icon: 'i-carbon-bot',      path: '/admin/settings/bot-protection' },
      { id: 'firewall',       labelKey: 'kanri.shell.nav.views.firewall',       icon: 'i-carbon-security', path: '/admin/firewall' },
    ] },
    { id: 'operations', titleKey: 'kanri.shell.nav.groups.operations', views: [
      { id: 'media-settings', labelKey: 'kanri.shell.nav.views.mediaProcessing', icon: 'i-carbon-image',           path: '/admin/settings/media' },
      { id: 'git',            labelKey: 'kanri.shell.nav.views.versions',        icon: 'i-carbon-recently-viewed', path: '/admin/settings/git' },
      { id: 'investigations', labelKey: 'investigations.title', icon: 'i-carbon-security', path: '/admin/investigations' },
      { id: 'logs',           labelKey: 'kanri.shell.nav.views.logs',            icon: 'i-carbon-catalog',         path: '/admin/logs' },
    ] },
  ] },
]

// view id -> { domain, group } index, built once from HOUSE_DOMAINS.
const HOUSE_INDEX = new Map<string, { domain: Domain; group: string }>()
for (const d of HOUSE_DOMAINS)
  for (const g of d.groups)
    for (const v of g.views) HOUSE_INDEX.set(v.id, { domain: d.id, group: g.id })

export interface Nav { level: Level; domain: Domain; view: string; group: string; space?: string }

// Per-space domains. Views live at /s/<space>/<viewId>; the `path` field is
// unused here (built at runtime via spaceViewPath) since it depends on the
// active space slug.
export const SPACE_DOMAINS: DomainDef[] = [
  { id: 'manage', labelKey: 'kanri.shell.nav.areas.manage', icon: 'i-carbon-grid', groups: [
    { id: 'content', titleKey: 'kanri.shell.nav.groups.content', views: [
      { id: 'overview', labelKey: 'kanri.shell.nav.views.overview', icon: 'i-carbon-dashboard',      path: '' },
      { id: 'write',    labelKey: 'kanri.shell.nav.views.write',    icon: 'i-carbon-edit',           path: '' },
      { id: 'posts',    labelKey: 'kanri.shell.nav.views.posts',    icon: 'i-carbon-document',       path: '' },
      { id: 'pages',    labelKey: 'kanri.shell.nav.views.pages',    icon: 'i-carbon-document-blank', path: '' },
      { id: 'media',    labelKey: 'kanri.shell.nav.views.media',    icon: 'i-carbon-image',          path: '' },
    ] },
  ] },
  { id: 'customize', labelKey: 'kanri.shell.nav.areas.customize', icon: 'i-carbon-paint-brush', groups: [
    { id: 'appearance', titleKey: 'kanri.shell.nav.groups.appearance', views: [
      { id: 'customize',  labelKey: 'kanri.shell.nav.views.identityAppearance', icon: 'i-carbon-color-palette', path: '' },
      { id: 'portal',     labelKey: 'kanri.shell.nav.views.portal',             icon: 'i-carbon-home',          path: '' },
      { id: 'navigation', labelKey: 'kanri.shell.nav.views.navigation',         icon: 'i-carbon-tree-view',     path: '' },
    ] },
  ] },
  { id: 'admin', labelKey: 'kanri.shell.nav.areas.settings', icon: 'i-carbon-settings', groups: [
    { id: 'this space', titleKey: 'kanri.shell.nav.groups.thisSpace', views: [
      { id: 'settings',    labelKey: 'kanri.shell.nav.views.accessPublishing', icon: 'i-carbon-settings',      path: '' },
      { id: 'media-tags',  labelKey: 'tagLists.nav.mediaTags',                 icon: 'i-carbon-tag-group',     path: '' },
      { id: 'activity', labelKey: 'investigations.activityTitle', icon: 'i-carbon-recently-viewed', path: '' },
      { id: 'members',     labelKey: 'kanri.shell.nav.views.members',          icon: 'i-carbon-user-multiple', path: '' },
      { id: 'invitations', labelKey: 'kanri.shell.nav.views.invitations',      icon: 'i-carbon-send-alt',      path: '' },
    ] },
  ] },
]

// view id -> { domain, group } for the space level.
const SPACE_INDEX = new Map<string, { domain: Domain; group: string }>()
for (const d of SPACE_DOMAINS)
  for (const g of d.groups)
    for (const v of g.views) SPACE_INDEX.set(v.id, { domain: d.id, group: g.id })

/** Build the route path for a space view: /s/<space>/<viewId>. */
export function spaceViewPath(space: string, viewId: string): string {
  return `/s/${space}/${viewId}`
}

/**
 * Resolve the current route to shell nav coordinates.
 * `atom` is `route.meta.atom` (string | undefined). Falls back to the path
 * for hand-declared routes that carry no atom (the theme workspace).
 * Returns null when the path isn't part of the shell (caller keeps house Home).
 */
export function resolveNav(path: string, atom: string | undefined): Nav | null {
  // Account pages: rail + page only, no domain tabs (deriveShell empties them).
  // `domain` is a placeholder — there is no account domain. Editor settings
  // joined this list when it graduated from a modal to a full page: it's a
  // personal (user-scope) surface like profile/MFA, not an instance-wide one.
  if (path === '/profile' || path === '/setup-mfa' || path === '/settings/editor') {
    return {
      level: 'account', domain: 'manage',
      view: path === '/profile' ? 'profile' : path === '/setup-mfa' ? 'setup-mfa' : 'editor-settings',
      group: '',
    }
  }
  // Space level: /s/<space>(/<view>)?
  const sm = path.match(/^\/s\/([^/]+)(?:\/([^/]+))?/)
  if (sm) {
    const space = sm[1]
    const view = sm[2] || 'overview'
    const hit = SPACE_INDEX.get(view)
    if (hit) return { level: 'space', domain: hit.domain, view, group: hit.group, space }
    // unknown view → fall back to overview
    return { level: 'space', domain: 'manage', view: 'overview', group: 'content', space }
  }
  // Match actual section paths before atom metadata (all settings children
  // inherit the same atom). Longest match also preserves workspace subroutes.
  const normalized = path === '/admin/settings' ? '/admin/settings/general' : path
  const destination = HOUSE_DOMAINS.flatMap(d => d.groups.flatMap(g => g.views))
    .filter(v => normalized === v.path || normalized.startsWith(`${v.path}/`))
    .sort((a, b) => b.path.length - a.path.length)[0]
  if (destination) {
    const hit = HOUSE_INDEX.get(destination.id)!
    return { level: 'global', domain: hit.domain, view: destination.id, group: hit.group }
  }
  const id = atom ?? (path.replace(/^\/admin\//, '').split('/')[0] ?? '')
  const hit = HOUSE_INDEX.get(id)
  if (!hit) return null
  return { level: 'global', domain: hit.domain, view: id, group: hit.group }
}
