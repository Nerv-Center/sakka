import { request } from './http-request'
import { noContent } from './validate'
import type { UploadAllowance, UserAccess, UserEntry, UserListResponse } from './types'
import {
  UserListResponse as UserListResponseSchema,
  UserEntry as UserEntrySchema,
  UserAccess as UserAccessSchema,
  DeletedId as DeletedIdSchema,
  UploadAllowance as UploadAllowanceSchema,
} from './generated'

// --- Users ---

export async function listUsers(): Promise<UserEntry[]> {
  const res = await request('/admin/users', {}, UserListResponseSchema)
  return res.users
}

/** The user list with the site's default upload allowance
 *  (`default_upload_allowance_bytes`, null or absent when there is none). */
export function getUserList(): Promise<UserListResponse> {
  return request('/admin/users', {}, UserListResponseSchema)
}

export function updateUserRole(id: number, role: string): Promise<UserEntry> {
  return request(`/admin/users/${id}/role`, {
    method: 'PATCH',
    body: JSON.stringify({ role }),
  }, UserEntrySchema)
}

export function setUserDisabled(id: number, disabled: boolean): Promise<UserAccess> {
  return request(`/admin/users/${id}/access`, {
    method: 'PATCH',
    body: JSON.stringify({ disabled }),
  }, UserAccessSchema)
}

/** Sets an account's upload allowance: `'default'` follows the site default,
 *  `'none'` removes the limit, a number is the limit in bytes. */
export function updateUploadAllowance(id: number, allowance: 'default' | 'none' | number): Promise<UploadAllowance> {
  return request(`/admin/users/${id}/upload-allowance`, {
    method: 'PUT',
    body: JSON.stringify({ allowance }),
  }, UploadAllowanceSchema)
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
