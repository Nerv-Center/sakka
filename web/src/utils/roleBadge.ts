/** Maps a system role (admin, user) to its Badge variant. */
export function systemRoleBadgeVariant(role: string): string {
  const map: Record<string, string> = { admin: 'red', user: 'indigo' }
  return map[role] ?? 'gray'
}
