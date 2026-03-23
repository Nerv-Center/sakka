<script setup lang="ts">
import { ref } from 'vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { listUsers, updateUserRole, deleteUser } from '@/api/client'
import type { UserEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const users = ref<UserEntry[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  users.value = await listUsers()
}, error)

const ROLES = ['admin', 'moderator', 'editor', 'author', 'viewer']

function roleBadgeVariant(role: string): string {
  const map: Record<string, string> = { admin: 'red', moderator: 'indigo', editor: 'blue', author: 'emerald', viewer: 'gray' }
  return map[role] ?? 'gray'
}

async function handleRoleChange(user: UserEntry, newRole: string) {
  if (newRole === user.role) return
  try {
    const updated = await updateUserRole(user.id, newRole)
    const idx = users.value.findIndex(u => u.id === updated.id)
    if (idx !== -1) users.value[idx] = updated
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update role')
  }
}

async function handleDelete(user: UserEntry) {
  if (!confirm(`Delete user "${user.username}"? This cannot be undone.`)) return
  try {
    await deleteUser(user.id)
    users.value = users.value.filter(u => u.id !== user.id)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete user')
  }
}

function formatDate(ts: number): string {
  return new Date(ts * 1000).toLocaleDateString()
}
</script>

<template>
  <PageHeader title="Users" :count="`${users.length} users`" />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading users..." />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <EmptyState v-else-if="users.length === 0" icon="i-carbon-user-multiple">
      No users found.
    </EmptyState>

    <table v-else class="w-full text-sm">
      <thead>
        <tr class="text-left text-xs text-gray-400 uppercase tracking-wide border-b border-gray-100">
          <th class="pb-2 font-medium">Username</th>
          <th class="pb-2 font-medium">Role</th>
          <th class="pb-2 font-medium">Email</th>
          <th class="pb-2 font-medium">Created</th>
          <th class="pb-2 font-medium text-right">Actions</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="user in users"
          :key="user.id"
          class="border-b border-gray-50 hover:bg-gray-50/50"
        >
          <td class="py-2.5">
            <div class="font-medium text-gray-800">{{ user.username }}</div>
            <div v-if="user.display_name" class="text-xs text-gray-400">{{ user.display_name }}</div>
          </td>
          <td class="py-2.5">
            <select
              :value="user.role"
              class="text-xs border border-gray-200 rounded px-1.5 py-0.5 bg-white"
              @change="handleRoleChange(user, ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="r in ROLES" :key="r" :value="r">{{ r }}</option>
            </select>
          </td>
          <td class="py-2.5 text-gray-500">{{ user.email ?? '—' }}</td>
          <td class="py-2.5 text-gray-400">{{ formatDate(user.created_at) }}</td>
          <td class="py-2.5 text-right">
            <button
              class="text-xs text-red-500 hover:text-red-700"
              @click="handleDelete(user)"
            >Delete</button>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
