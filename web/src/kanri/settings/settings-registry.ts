// web/src/kanri/settings/settings-registry.ts
//
// The frontend settings registry — the single source declaring, per setting:
// its scope (instance / space / inheritable), where its value lives at each
// scope, and how to render its control. The scope-aware SettingsSurface filters
// this list by the active scope so the right subset renders automatically.
//
// Storage is split-brain by design (and we bridge, not unify):
//   - instance defaults live in the KV `settings` store, surfaced on the
//     GET /settings response (config.* / runtime_settings.*) and written via
//     updateSettings(); `instanceField` names the UpdateSettings field.
//   - space overrides are nullable typed columns on the `spaces` row, surfaced
//     on SpaceInfo and written via updateSpace(); `spaceField` names the column.
//   - effective value at a space = spaceOverride ?? instanceDefault.
//
// v1 inheritable set = theme, default_visibility, default_license ONLY. `layout`
// is deliberately excluded: its space override is a single preset name while its
// instance representation is the granular layout.* keys, so the two must be
// reconciled before it can be a clean scalar inheritable (it is the motivating
// `group` case, not built here).

export type SettingScope = 'instance' | 'space' | 'inheritable'
export type SettingKind = 'scalar' | 'group'
export type SettingControl = 'text' | 'select' | 'toggle' | 'theme-picker' | 'license'

export interface SettingDescriptor {
  /** Stable identifier, unique across the registry. */
  key: string
  /** Human label shown next to the control. */
  label: string
  /** Section heading the row sorts under. */
  group: string
  scope: SettingScope
  /** 'group' settings delegate to a focused editor (future); v1 is all 'scalar'. */
  kind: SettingKind
  control: SettingControl
  /** Optional hint text under the control. */
  hint?: string
  /** For control === 'select': the option list (slug doubles as value). */
  options?: { name: string; slug: string }[]
  /** UpdateSettings field (the instance default). Required for instance + inheritable. */
  instanceField?: string
  /** SpaceInfo column (the per-space override). Required for space + inheritable. */
  spaceField?: string
  /** When true, this row appears in a SPACE surface only for an instance admin. */
  adminOnlyInSpace?: boolean
}

// The v1 registry. Intentionally small — adoption is incremental (per the
// design's non-goal of a big-bang migration). Add a descriptor here and it
// lands in the right scope automatically.
export const SETTINGS_REGISTRY: SettingDescriptor[] = [
  // ── Inheritable (instance default ↔ space override) ──────────────────────
  {
    key: 'theme', label: 'Theme', group: 'Appearance',
    scope: 'inheritable', kind: 'scalar', control: 'theme-picker',
    hint: 'Default theme for content pages. A space may override it.',
    instanceField: 'default_theme', spaceField: 'theme',
  },
  {
    key: 'default_visibility', label: 'Default post visibility', group: 'Content',
    scope: 'inheritable', kind: 'scalar', control: 'select',
    hint: 'New posts inherit this visibility unless overridden per post.',
    options: [
      { name: 'Public', slug: 'public' },
      { name: 'Unlisted', slug: 'unlisted' },
    ],
    instanceField: 'default_visibility', spaceField: 'default_visibility',
  },
  {
    key: 'default_license', label: 'Default license', group: 'Content',
    scope: 'inheritable', kind: 'scalar', control: 'license',
    hint: 'Copyright license shown on posts unless overridden per post.',
    instanceField: 'default_license', spaceField: 'default_license',
  },

  // ── Space-only (identity / presentation — never at instance) ─────────────
  {
    key: 'name', label: 'Name', group: 'Identity',
    scope: 'space', kind: 'scalar', control: 'text',
    spaceField: 'name',
  },
  {
    key: 'description', label: 'Description', group: 'Identity',
    scope: 'space', kind: 'scalar', control: 'text',
    hint: 'A short tagline for this space.',
    spaceField: 'description',
  },
  {
    key: 'space_type', label: 'Type', group: 'Identity',
    scope: 'space', kind: 'scalar', control: 'select',
    options: [
      { name: 'Blog', slug: 'blog' },
      { name: 'Wiki', slug: 'wiki' },
      { name: 'Notes', slug: 'notes' },
    ],
    spaceField: 'space_type',
  },
  {
    key: 'visibility', label: 'Space visibility', group: 'Identity',
    scope: 'space', kind: 'scalar', control: 'select',
    hint: "This space's own discoverability (distinct from default post visibility).",
    options: [
      { name: 'Public', slug: 'public' },
      { name: 'Unlisted', slug: 'unlisted' },
      { name: 'Private', slug: 'private' },
    ],
    spaceField: 'visibility',
  },

  // ── Space surface, instance-admin only (infra assignment pointers) ───────
  {
    key: 'git_remote', label: 'Git remote', group: 'Infrastructure',
    scope: 'space', kind: 'scalar', control: 'text',
    hint: 'Named remote this space mirrors to. Instance-admin only.',
    spaceField: 'git_remote', adminOnlyInSpace: true,
  },
  {
    key: 'backend_name', label: 'Storage backend', group: 'Infrastructure',
    scope: 'space', kind: 'scalar', control: 'text',
    hint: 'Named media backend for this space. Instance-admin only.',
    spaceField: 'backend_name', adminOnlyInSpace: true,
  },
]

/**
 * Returns a predicate that decides whether a descriptor is rendered at the
 * given scope. `null` = instance/house scope; a slug string = a space scope.
 *
 * - instance scope: instance-only + inheritable (these ARE the defaults).
 * - space scope:    space-only + inheritable (instance-only sections vanish).
 */
export function scopeApplies(scope: string | null): (d: SettingDescriptor) => boolean {
  return (d: SettingDescriptor) => {
    if (d.scope === 'inheritable') return true
    return scope === null ? d.scope === 'instance' : d.scope === 'space'
  }
}

/** An override is "unset" when it is null, undefined, or the empty string. */
function isUnset(override: string | null | undefined): boolean {
  return override === null || override === undefined || override === ''
}

/** Effective value at a space = the override when set, else the instance default. */
export function effectiveValue(
  _d: SettingDescriptor,
  instanceDefault: string,
  override: string | null | undefined,
): string {
  return isUnset(override) ? instanceDefault : (override as string)
}

/** True when the space holds its own value (i.e. is NOT inheriting). */
export function isOverridden(
  _d: SettingDescriptor,
  override: string | null | undefined,
): boolean {
  return !isUnset(override)
}
