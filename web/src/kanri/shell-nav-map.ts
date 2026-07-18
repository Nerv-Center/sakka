// web/src/kanri/shell-nav-map.ts
//
// Single source of nav truth for the scope-primary shell. Maps a route to
// (level, domain, view, group) and declares the domain/group/view structure
// the rail + tabs + sub-nav render from. Pure data — no Vue.

export type Level = 'global' | 'space' | 'account'
export type Domain = 'write' | 'manage' | 'admin'

export interface ViewDef { id: string; label: string; icon: string; path: string }
export interface GroupDef { title: string; views: ViewDef[] }
export interface DomainDef { id: Domain; label: string; icon: string; groups: GroupDef[] }

// House (global) domains. Manage = cross-space content; Admin = the site
// console, grouped because it holds many views.
export const HOUSE_DOMAINS: DomainDef[] = [
  { id: 'manage', label: 'Manage', icon: 'i-carbon-grid', groups: [
    { title: 'Across spaces', views: [
      { id: 'dashboard', label: 'Home',      icon: 'i-carbon-dashboard',  path: '/admin/dashboard' },
      { id: 'posts',     label: 'All posts', icon: 'i-carbon-document',   path: '/admin/posts' },
      { id: 'media',     label: 'All media', icon: 'i-carbon-image',      path: '/admin/media' },
      { id: 'library',   label: 'Library',   icon: 'i-carbon-catalog',    path: '/admin/library' },
      { id: 'spaces',    label: 'Spaces',    icon: 'i-carbon-categories', path: '/admin/spaces' },
      { id: 'trash',     label: 'Trash',     icon: 'i-carbon-trash-can',     path: '/admin/trash' },
      { id: 'pages',     label: 'Pages',     icon: 'i-carbon-document-blank', path: '/admin/pages' },
    ] },
  ] },
  { id: 'admin', label: 'Admin', icon: 'i-carbon-settings', groups: [
    { title: 'Appearance', views: [
      { id: 'themes',     label: 'Themes',     icon: 'i-carbon-paint-brush', path: '/admin/themes' },
      { id: 'addons',     label: 'Addons',     icon: 'i-carbon-plug',        path: '/admin/addons' },
      { id: 'portal',     label: 'Portal',     icon: 'i-carbon-home',        path: '/admin/portal' },
      { id: 'layout',     label: 'Layout',     icon: 'i-carbon-grid',        path: '/admin/layout' },
      { id: 'snippets',   label: 'Snippets',   icon: 'i-carbon-terminal',    path: '/admin/snippets' },
    ] },
    { title: 'Access', views: [
      { id: 'users',       label: 'Users',       icon: 'i-carbon-user-multiple', path: '/admin/users' },
      { id: 'invitations', label: 'Invitations', icon: 'i-carbon-send-alt',      path: '/admin/invitations' },
    ] },
    { title: 'Defense', views: [
      { id: 'bot-protection', label: 'Bot Protection', icon: 'i-carbon-bot',      path: '/admin/settings/bot-protection' },
      { id: 'firewall',       label: 'Firewall',       icon: 'i-carbon-security', path: '/admin/firewall' },
      { id: 'audit',          label: 'Audit Log',      icon: 'i-carbon-activity', path: '/admin/audit' },
      { id: 'baitai',         label: 'Encoder Queue',  icon: 'i-carbon-task',     path: '/admin/baitai' },
    ] },
    { title: 'Site', views: [
      { id: 'settings', label: 'Settings', icon: 'i-carbon-settings', path: '/admin/settings' },
    ] },
  ] },
]

// view id -> { domain, group } index, built once from HOUSE_DOMAINS.
const HOUSE_INDEX = new Map<string, { domain: Domain; group: string }>()
for (const d of HOUSE_DOMAINS)
  for (const g of d.groups)
    for (const v of g.views) HOUSE_INDEX.set(v.id, { domain: d.id, group: g.title.toLowerCase() })

export interface Nav { level: Level; domain: Domain; view: string; group: string; space?: string }

// Per-space domains. Views live at /s/<space>/<viewId>; the `path` field is
// unused here (built at runtime via spaceViewPath) since it depends on the
// active space slug.
export const SPACE_DOMAINS: DomainDef[] = [
  { id: 'write', label: 'Write', icon: 'i-carbon-edit', groups: [
    { title: 'Author', views: [
      { id: 'write', label: 'Write', icon: 'i-carbon-edit', path: '' },
    ] },
  ] },
  { id: 'manage', label: 'Manage', icon: 'i-carbon-grid', groups: [
    { title: 'Content', views: [
      { id: 'overview', label: 'Overview', icon: 'i-carbon-dashboard', path: '' },
      { id: 'posts',    label: 'Posts',    icon: 'i-carbon-document',  path: '' },
      { id: 'media',    label: 'Media',    icon: 'i-carbon-image',     path: '' },
    ] },
  ] },
  { id: 'admin', label: 'Admin', icon: 'i-carbon-settings', groups: [
    { title: 'This space', views: [
      { id: 'settings',    label: 'Settings',    icon: 'i-carbon-settings',      path: '' },
      { id: 'portal',      label: 'Portal',      icon: 'i-carbon-home',          path: '' },
      { id: 'members',     label: 'Members',     icon: 'i-carbon-user-multiple', path: '' },
      { id: 'invitations', label: 'Invitations', icon: 'i-carbon-send-alt',      path: '' },
    ] },
  ] },
]

// view id -> { domain, group } for the space level.
const SPACE_INDEX = new Map<string, { domain: Domain; group: string }>()
for (const d of SPACE_DOMAINS)
  for (const g of d.groups)
    for (const v of g.views) SPACE_INDEX.set(v.id, { domain: d.id, group: g.title.toLowerCase() })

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
  // Theme workspace sub-routes have no atom; collapse to the themes view.
  if (path.startsWith('/admin/themes')) {
    return { level: 'global', domain: 'admin', view: 'themes', group: 'appearance' }
  }
  const id = atom ?? (path.replace(/^\/admin\//, '').split('/')[0] ?? '')
  const hit = HOUSE_INDEX.get(id)
  if (!hit) return null
  return { level: 'global', domain: hit.domain, view: id, group: hit.group }
}
