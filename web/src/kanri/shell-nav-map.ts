// web/src/kanri/shell-nav-map.ts
//
// Single source of nav truth for the scope-primary shell. Maps a route to
// (level, domain, view, group) and declares the domain/group/view structure
// the rail + tabs + sub-nav render from. Pure data — no Vue.

export type Level = 'global' | 'space' | 'account'
export type Domain = 'manage' | 'customize' | 'admin'

export interface ViewDef { id: string; label: string; icon: string; path: string }
export interface GroupDef { title: string; views: ViewDef[] }
export interface DomainDef { id: Domain; label: string; icon: string; groups: GroupDef[] }

// Scope selects the owner; these areas select the kind of work.
// Keep historical URLs and the internal admin ID for compatibility.
export const HOUSE_DOMAINS: DomainDef[] = [
  { id: 'manage', label: 'Manage', icon: 'i-carbon-grid', groups: [
    { title: 'Across spaces', views: [
      { id: 'dashboard', label: 'Home',      icon: 'i-carbon-dashboard',  path: '/admin/dashboard' },
      { id: 'posts',     label: 'Posts',     icon: 'i-carbon-document',   path: '/admin/posts' },
      { id: 'media',     label: 'Media',     icon: 'i-carbon-image',      path: '/admin/media' },
      { id: 'baitai',    label: 'Encoding',  icon: 'i-carbon-task',       path: '/admin/baitai' },
      { id: 'library',   label: 'Library',   icon: 'i-carbon-catalog',    path: '/admin/library' },
      { id: 'spaces',    label: 'Spaces',    icon: 'i-carbon-categories', path: '/admin/spaces' },
      { id: 'trash',     label: 'Trash',     icon: 'i-carbon-trash-can',     path: '/admin/trash' },
      { id: 'pages',     label: 'Pages',     icon: 'i-carbon-document-blank', path: '/admin/pages' },
    ] },
  ] },
  { id: 'customize', label: 'Customize', icon: 'i-carbon-paint-brush', groups: [
    { title: 'Appearance', views: [
      { id: 'identity', label: 'Identity & language', icon: 'i-carbon-identification', path: '/admin/settings/identity' },
      { id: 'appearance', label: 'Appearance', icon: 'i-carbon-color-palette', path: '/admin/settings/appearance' },
      { id: 'branding', label: 'Branding', icon: 'i-carbon-star', path: '/admin/settings/branding' },
      { id: 'themes',     label: 'Themes',     icon: 'i-carbon-paint-brush', path: '/admin/themes' },
      { id: 'portal',     label: 'Portal',     icon: 'i-carbon-home',        path: '/admin/portal' },
      { id: 'layout',     label: 'Layout',     icon: 'i-carbon-grid',        path: '/admin/layout' },
      { id: 'snippets',   label: 'Snippets',   icon: 'i-carbon-terminal',    path: '/admin/snippets' },
    ] },
  ] },
  { id: 'admin', label: 'Settings', icon: 'i-carbon-settings', groups: [
    { title: 'Configuration', views: [
      { id: 'general', label: 'General', icon: 'i-carbon-settings', path: '/admin/settings/general' },
      { id: 'content', label: 'Publishing', icon: 'i-carbon-document', path: '/admin/settings/content' },
      { id: 'integrations', label: 'Integrations', icon: 'i-carbon-api', path: '/admin/settings/integrations' },
      { id: 'addons', label: 'Addons', icon: 'i-carbon-plug', path: '/admin/addons' },
    ] },
    { title: 'Access', views: [
      { id: 'users',       label: 'Users',       icon: 'i-carbon-user-multiple', path: '/admin/users' },
      { id: 'invitations', label: 'Invitations', icon: 'i-carbon-send-alt',      path: '/admin/invitations' },
      { id: 'space-permissions', label: 'Space permissions', icon: 'i-carbon-unlocked', path: '/admin/settings/space-permissions' },
    ] },
    { title: 'Security', views: [
      { id: 'security', label: 'Authentication', icon: 'i-carbon-locked', path: '/admin/settings/security' },
      { id: 'bot-protection', label: 'Bot Protection', icon: 'i-carbon-bot',      path: '/admin/settings/bot-protection' },
      { id: 'firewall',       label: 'Firewall',       icon: 'i-carbon-security', path: '/admin/firewall' },
    ] },
    { title: 'Operations', views: [
      { id: 'media-settings', label: 'Media processing', icon: 'i-carbon-image', path: '/admin/settings/media' },
      { id: 'git', label: 'Versions', icon: 'i-carbon-recently-viewed', path: '/admin/settings/git' },
      { id: 'logs',           label: 'Logs',           icon: 'i-carbon-catalog',  path: '/admin/logs' },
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
  { id: 'manage', label: 'Manage', icon: 'i-carbon-grid', groups: [
    { title: 'Content', views: [
      { id: 'overview', label: 'Overview', icon: 'i-carbon-dashboard', path: '' },
      { id: 'write', label: 'Write', icon: 'i-carbon-edit', path: '' },
      { id: 'posts',    label: 'Posts',    icon: 'i-carbon-document',  path: '' },
      { id: 'pages',    label: 'Pages',    icon: 'i-carbon-document-blank', path: '' },
      { id: 'media',    label: 'Media',    icon: 'i-carbon-image',     path: '' },
    ] },
  ] },
  { id: 'customize', label: 'Customize', icon: 'i-carbon-paint-brush', groups: [
    { title: 'Appearance', views: [
      { id: 'customize', label: 'Identity & appearance', icon: 'i-carbon-color-palette', path: '' },
      { id: 'portal', label: 'Portal', icon: 'i-carbon-home', path: '' },
      { id: 'navigation', label: 'Navigation', icon: 'i-carbon-tree-view', path: '' },
    ] },
  ] },
  { id: 'admin', label: 'Settings', icon: 'i-carbon-settings', groups: [
    { title: 'This space', views: [
      { id: 'settings',    label: 'Access & publishing',    icon: 'i-carbon-settings',      path: '' },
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
