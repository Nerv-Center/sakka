export type MfaMode = 'optional' | 'required' | 'exempt'

export interface ZonePolicy {
  allowed: boolean
  mfa: MfaMode
}

export interface ZonePolicies {
  local: ZonePolicy
  lan: ZonePolicy
  wan: ZonePolicy
}

export interface MacConfig {
  roles: Record<string, ZonePolicies>
  users: Record<string, ZonePolicies>
}

export interface UserOverride {
  userId: string
  policies: ZonePolicies
}

/** The backend stores user policy keys in a HashMap<i64, ...>, while the web
 * API exposes user IDs as safe JavaScript numbers. Return the canonical JSON
 * object key or null when the free-text input cannot represent such an ID. */
export function normalizeUserId(raw: string): string | null {
  const trimmed = raw.trim()
  if (!/^\d+$/.test(trimmed)) return null
  const id = Number(trimmed)
  return Number.isSafeInteger(id) && id > 0 ? String(id) : null
}

export function lowersProtection(before: ZonePolicy, after: ZonePolicy): boolean {
  if (!before.allowed && after.allowed) return true
  if (before.mfa === 'required' && after.mfa !== 'required') return true
  if (before.mfa === 'optional' && after.mfa === 'exempt') return true
  return false
}

export function parseMacConfig(raw: string | undefined): MacConfig {
  if (!raw) return { roles: {}, users: {} }
  try {
    const parsed: unknown = JSON.parse(raw)
    if (typeof parsed === 'object' && parsed !== null) {
      const obj = parsed as Record<string, unknown>
      return {
        roles: (typeof obj.roles === 'object' && obj.roles !== null ? obj.roles : {}) as Record<string, ZonePolicies>,
        users: (typeof obj.users === 'object' && obj.users !== null ? obj.users : {}) as Record<string, ZonePolicies>,
      }
    }
  } catch { /* Invalid stored JSON falls back to the safe page defaults. */ }
  return { roles: {}, users: {} }
}

function cloneZonePolicies(src: ZonePolicies): ZonePolicies {
  return {
    local: { ...src.local },
    lan: { ...src.lan },
    wan: { ...src.wan },
  }
}

export function buildMacConfig(
  rolePolicies: Record<string, ZonePolicies>,
  userOverrides: readonly UserOverride[],
): MacConfig {
  const roles: Record<string, ZonePolicies> = {}
  for (const [role, policies] of Object.entries(rolePolicies)) {
    roles[role] = cloneZonePolicies(policies)
  }
  const users: Record<string, ZonePolicies> = {}
  for (const override of userOverrides) {
    const id = override.userId.trim()
    if (id) users[id] = cloneZonePolicies(override.policies)
  }
  return { roles, users }
}
