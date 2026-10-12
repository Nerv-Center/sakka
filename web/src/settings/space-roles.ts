import type { MySpacePermission } from '@/api/types'

// Keep UI policy choices tied to the server's closed space-role vocabulary.
export type SpaceRole = NonNullable<MySpacePermission['role']>
export const SPACE_ROLE_ORDER = ['reader', 'author', 'editor', 'space-admin'] as const satisfies readonly SpaceRole[]

export function isSpaceRole(value: unknown): value is SpaceRole {
  return SPACE_ROLE_ORDER.some(role => role === value)
}
