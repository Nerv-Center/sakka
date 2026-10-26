import { request } from './http-request'
import { noContent } from './validate'
import type { UserEntry } from './types'
import { UserListResponse as UserListResponseSchema, UserEntry as UserEntrySchema, DeletedId as DeletedIdSchema } from './generated'

// --- Users ---

export async function listUsers(): Promise<UserEntry[]> {
  const res = await request('/admin/users', {}, UserListResponseSchema)
  return res.users
}

export function updateUserRole(id: number, role: string): Promise<UserEntry> {
  return request(`/admin/users/${id}/role`, {
    method: 'PATCH',
    body: JSON.stringify({ role }),
  }, UserEntrySchema)
}

/** The engine returns `{ deleted: <user id> }`, not a flag — the deleted
 *  user's own id echoed back, same shape as `DeletedId` elsewhere. */
export function deleteUser(id: number): Promise<{ deleted: number }> {
  return request(`/admin/users/${id}`, { method: 'DELETE' }, DeletedIdSchema)
}

export function changePassword(current: string, newPassword: string): Promise<void> {
  return request('/auth/password', {
    method: 'PUT',
    body: JSON.stringify({ current, new: newPassword }),
  }, noContent)
}

export function resetUserPassword(userId: number, newPassword: string): Promise<void> {
  return request(`/admin/users/${userId}/reset_password`, {
    method: 'PUT',
    body: JSON.stringify({ new: newPassword }),
  }, noContent)
}

