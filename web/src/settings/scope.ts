import { patchInstanceSettings, patchUserSettings, patchSpaceSettings, type PatchSettingsResponse } from '@/api/client'

export type SettingScopeRef =
  | { kind: 'instance' }
  | { kind: 'user' }
  | { kind: 'space'; slug: string }

export const INSTANCE_SCOPE: SettingScopeRef = { kind: 'instance' }
export const USER_SCOPE: SettingScopeRef = { kind: 'user' }
export function spaceScope(slug: string): SettingScopeRef { return { kind: 'space', slug } }

export function patchForScope(scope: SettingScopeRef, patch: Record<string, unknown>): Promise<PatchSettingsResponse> {
  switch (scope.kind) {
    case 'instance': return patchInstanceSettings(patch)
    case 'user': return patchUserSettings(patch)
    case 'space': return patchSpaceSettings(scope.slug, patch)
  }
}
