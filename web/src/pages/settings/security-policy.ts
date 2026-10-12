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

/** Match serde defaults in sakka-auth::mac, rather than inventing a UI policy. */
export function defaultZonePolicies(): ZonePolicies {
  return {
    local: { allowed: true, mfa: 'optional' },
    lan: { allowed: true, mfa: 'optional' },
    wan: { allowed: true, mfa: 'optional' },
  }
}

function policyObject(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Invalid authentication policy')
  return value as Record<string, unknown>
}

function parsePolicyMap(value: unknown): Record<string, ZonePolicies> {
  const source = value === undefined ? {} : policyObject(value)
  return Object.fromEntries(Object.entries(source).map(([key, raw]) => {
    const entry = policyObject(raw)
    const policies = defaultZonePolicies()
    for (const zone of ['local', 'lan', 'wan'] as const) {
      if (entry[zone] === undefined) continue
      const policy = policyObject(entry[zone])
      if (policy.allowed !== undefined) {
        if (typeof policy.allowed !== 'boolean') throw new Error('Invalid authentication policy')
        policies[zone].allowed = policy.allowed
      }
      if (policy.mfa !== undefined) {
        if (policy.mfa !== 'optional' && policy.mfa !== 'required' && policy.mfa !== 'exempt') throw new Error('Invalid authentication policy')
        policies[zone].mfa = policy.mfa
      }
    }
    return [key, policies]
  }))
}

export function parseMacConfig(raw: string | undefined): MacConfig {
  if (raw === undefined) return { roles: {}, users: {} }
  const obj = policyObject(JSON.parse(raw))
  return { roles: parsePolicyMap(obj.roles), users: parsePolicyMap(obj.users) }
}

/** Mirror the server's non-local admin MFA floor without changing stored values. */
export function hasEnforcedMfa(role: string | undefined, zone: keyof ZonePolicies): boolean {
  return role === 'admin' && zone !== 'local'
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
