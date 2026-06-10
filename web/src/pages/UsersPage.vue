<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import Badge from '@/components/ui/Badge.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import IconButton from '@/components/ui/IconButton.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useTableFilters } from '@/composables/useTableFilters'
import { useDateFilter } from '@/composables/useDateFilter'
import { listUsers, updateUserRole, deleteUser, resetUserPassword } from '@/api/client'
import type { UserEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import BaseModal from '@/components/ui/BaseModal.vue'
import FormField from '@/components/ui/FormField.vue'

const { t } = useI18n()

const users = ref<UserEntry[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  users.value = await listUsers()
}, error)

// ── Filters ────────────────────────────────────────────────────────────────

const filterRole = ref('')
const roleOptions = computed(() => [
  { value: 'admin', label: t('roles.admin') },
  { value: 'user', label: t('roles.user') },
])

const filterOrigin = ref('')
const originOptions = computed(() => {
  const providers = new Set(users.value.flatMap(u => u.providers))
  const opts = [{ value: 'local', label: 'local' }]
  for (const p of [...providers].sort()) opts.push({ value: p, label: p })
  return opts
})

const dateFilter = useDateFilter([
  { value: '7', label: 'Last 7 days', days: 7 },
  { value: '30', label: 'Last 30 days', days: 30 },
  { value: '90', label: 'Last 90 days', days: 90 },
])
const dateSelectRef = ref<InstanceType<typeof OptionSelect> | null>(null)

function onCustomRangeChange() {
  if (dateFilter.applyCustomRange()) dateSelectRef.value?.close()
}

const { filtered: filteredUsers, activeCount: activeFilterCount } = useTableFilters(
  users,
  [
    {
      key: 'role',
      value: filterRole,
      predicate: (u, v) => !v || u.role === v,
    },
    {
      key: 'origin',
      value: filterOrigin,
      predicate: (u, v) => {
        if (!v) return true
        if (v === 'local') return u.providers.length === 0
        return u.providers.includes(v)
      },
    },
    {
      key: 'date',
      value: dateFilter.preset,
      predicate: u => dateFilter.matches(new Date(u.created_at * 1000).toISOString()),
      isActive: () => dateFilter.active.value,
    },
  ],
)

const columns: ColumnDef[] = [
  { key: 'username', label: 'Username', sortable: true },
  { key: 'role', label: 'Role', sortable: true },
  { key: 'email', label: 'Email', sortable: true },
  { key: 'providers', label: 'Origin', sortable: false },
  { key: 'created_at', label: 'Created', sortable: true },
  { key: '_actions', label: '', sortable: false },
]

const table = useDataTable<UserEntry>({
  rows: filteredUsers,
  columns,
  keyFn: r => String(r.id),
  searchFields: ['username', 'display_name', 'email', 'role'],
  defaultSort: { column: 'created_at', direction: 'desc' },
  pageSize: 25,
})

const ROLES = ['admin', 'user']

const pendingDelete = ref<UserEntry | null>(null)
const deleting = ref(false)

// ── Reset password modal ────────────────────────────────────────────────────

const pendingReset = ref<UserEntry | null>(null)
const resetNewPassword = ref('')
const resetConfirmPassword = ref('')
const resetting = ref(false)
const resetError = ref('')

function openResetModal(user: UserEntry) {
  pendingReset.value = user
  resetNewPassword.value = ''
  resetConfirmPassword.value = ''
  resetError.value = ''
}

function closeResetModal() {
  pendingReset.value = null
  resetNewPassword.value = ''
  resetConfirmPassword.value = ''
  resetError.value = ''
}

async function confirmReset() {
  const user = pendingReset.value
  if (!user) return

  if (resetNewPassword.value.length < 8) {
    resetError.value = t('admin.users.resetPassword.errorTooShort')
    return
  }
  if (resetNewPassword.value !== resetConfirmPassword.value) {
    resetError.value = t('admin.users.resetPassword.errorMismatch')
    return
  }

  resetting.value = true
  resetError.value = ''
  try {
    await resetUserPassword(user.id, resetNewPassword.value)
    closeResetModal()
  } catch (e: unknown) {
    resetError.value = toErrorMessage(e, 'Failed to reset password')
  } finally {
    resetting.value = false
  }
}

function roleBadgeVariant(role: string): string {
  const map: Record<string, string> = { admin: 'red', user: 'indigo' }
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

async function confirmDelete() {
  const user = pendingDelete.value
  if (!user) return
  deleting.value = true
  try {
    await deleteUser(user.id)
    users.value = users.value.filter(u => u.id !== user.id)
    pendingDelete.value = null
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete user')
  } finally {
    deleting.value = false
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

    <template v-else>
      <DataTable
        :rows="table.rows.value"
        :columns="table.visibleColumns.value"
        :sort="table.sort.value"
        :page="table.page.value"
        :total-pages="table.totalPages.value"
        :has-next="table.hasNext.value"
        :has-prev="table.hasPrev.value"
        :total-count="table.filtered.value.length"
        @sort="table.toggleSort"
        @next-page="table.nextPage"
        @prev-page="table.prevPage"
      >
        <template #toolbar>
          <DataTableToolbar
            v-model:search="table.search.value"
            :active-filter-count="activeFilterCount"
            expanded-placeholder="Search users..."
          >
            <template #filters>
              <OptionSelect v-model="filterRole" :options="roleOptions" placeholder="Role" icon="i-carbon-user-role" />
              <OptionSelect v-model="filterOrigin" :options="originOptions" placeholder="Origin" icon="i-carbon-connect" />
              <OptionSelect ref="dateSelectRef" v-model="dateFilter.preset.value" :options="dateFilter.presets" :label="dateFilter.label.value" placeholder="Joined" icon="i-carbon-calendar">
                <template #footer>
                  <div class="text-[11px] text-admin-muted font-medium mb-1.5">Custom range</div>
                  <div class="flex items-center gap-1.5" @mousedown.stop>
                    <input
                      v-model="dateFilter.customFrom.value"
                      type="date"
                      class="flex-1 min-w-0 px-1.5 py-1 text-[11px] rounded border border-admin-border outline-none focus:border-admin-accent bg-admin-surface text-admin-fg"
                      @change="onCustomRangeChange"
                    >
                    <span class="text-admin-muted text-[10px]">–</span>
                    <input
                      v-model="dateFilter.customTo.value"
                      type="date"
                      class="flex-1 min-w-0 px-1.5 py-1 text-[11px] rounded border border-admin-border outline-none focus:border-admin-accent bg-admin-surface text-admin-fg"
                      @change="onCustomRangeChange"
                    >
                  </div>
                </template>
              </OptionSelect>
            </template>
            <template #actions>
              <router-link :to="{ name: 'admin-invitations' }" class="btn-primary text-xs">
                <i class="i-carbon-send-alt mr-1" />Invite User
              </router-link>
            </template>
          </DataTableToolbar>
        </template>

        <template #row="{ row }">
          <td class="px-4 py-2.5">
            <div class="font-medium text-admin-fg">{{ row.username }}</div>
            <div v-if="row.display_name" class="text-xs text-admin-muted">{{ row.display_name }}</div>
          </td>
          <td class="px-4 py-2.5">
            <Badge :variant="roleBadgeVariant(row.role)" size="xs">{{ t(`roles.${row.role}`) || row.role }}</Badge>
          </td>
          <td class="px-4 py-2.5 text-admin-muted">{{ row.email ?? '&mdash;' }}</td>
          <td class="px-4 py-2.5">
            <div class="flex items-center gap-1">
              <Badge variant="gray" size="xs">local</Badge>
              <Badge v-for="p in row.providers" :key="p" variant="indigo" size="xs">{{ p }}</Badge>
            </div>
          </td>
          <td class="px-4 py-2.5 text-admin-muted">{{ formatDate(row.created_at) }}</td>
          <td class="px-4 py-2.5 text-right">
            <div class="flex items-center justify-end gap-2">
              <select
                :value="row.role"
                class="text-xs border border-admin-border rounded px-1.5 py-0.5 bg-admin-surface"
                @change="handleRoleChange(row, ($event.target as HTMLSelectElement).value)"
              >
                <option v-for="r in roleOptions" :key="r.value" :value="r.value">{{ r.label }}</option>
              </select>
              <IconButton
                icon="i-carbon-password"
                :label="t('admin.users.resetPassword.button')"
                @click="openResetModal(row)"
              />
              <IconButton
                icon="i-carbon-trash-can"
                label="Delete user"
                variant="danger"
                @click="pendingDelete = row"
              />
            </div>
          </td>
        </template>

        <template #card="{ row }">
          <div class="flex items-center justify-between mb-1.5">
            <div>
              <div class="font-medium text-sm text-admin-fg">{{ row.username }}</div>
              <div v-if="row.display_name" class="text-xs text-admin-muted">{{ row.display_name }}</div>
            </div>
            <Badge :variant="roleBadgeVariant(row.role)" size="xs">{{ t(`roles.${row.role}`) || row.role }}</Badge>
          </div>
          <div class="data-card-field">
            <span class="data-card-label">Email</span>
            <span class="data-card-value">{{ row.email ?? '—' }}</span>
            <span class="data-card-label">Origin</span>
            <span class="data-card-value">
              <span class="flex items-center gap-1">
                <Badge variant="gray" size="xs">local</Badge>
                <Badge v-for="p in row.providers" :key="p" variant="indigo" size="xs">{{ p }}</Badge>
              </span>
            </span>
            <span class="data-card-label">Created</span>
            <span class="data-card-value">{{ formatDate(row.created_at) }}</span>
          </div>
          <div class="flex gap-2 mt-2.5 pt-2 border-t border-admin-border">
            <select
              :value="row.role"
              class="flex-1 text-xs border border-admin-border rounded px-1.5 py-1 bg-admin-surface"
              @click.stop
              @change.stop="handleRoleChange(row, ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="r in ROLES" :key="r" :value="r">{{ r }}</option>
            </select>
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-admin-surface text-admin-muted border-none cursor-pointer hover:bg-admin-surface"
              @click.stop="openResetModal(row)"
            >{{ t('admin.users.resetPassword.button') }}</button>
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-red-50 text-red-500 border-none cursor-pointer hover:bg-red-100"
              @click.stop="pendingDelete = row"
            >Delete</button>
          </div>
        </template>

        <template #empty>
          <EmptyState icon="i-carbon-user-multiple">
            No users found.
          </EmptyState>
        </template>
      </DataTable>
    </template>
  </div>

  <ConfirmModal
    v-if="pendingDelete"
    title="Delete user"
    :message="`Permanently delete &quot;${pendingDelete.username}&quot;? This cannot be undone.`"
    confirm-label="Delete"
    :loading="deleting"
    @confirm="confirmDelete"
    @close="pendingDelete = null"
  />

  <BaseModal
    v-if="pendingReset"
    :title="t('admin.users.resetPassword.modalTitle')"
    @close="closeResetModal"
  >
    <form class="px-5 py-4 space-y-4" @submit.prevent="confirmReset">
      <p class="text-sm text-admin-muted">
        {{ pendingReset.username }}
      </p>

      <div
        v-if="resetError"
        class="rounded-lg bg-red-50 ring-1 ring-red-200 px-3 py-2 text-sm text-red-700"
      >
        {{ resetError }}
      </div>

      <FormField :label="t('admin.users.resetPassword.newLabel')">
        <input
          v-model="resetNewPassword"
          type="password"
          autocomplete="new-password"
          required
          class="w-full text-sm px-3 py-1.5 border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
        >
      </FormField>

      <FormField :label="t('admin.users.resetPassword.confirmLabel')">
        <input
          v-model="resetConfirmPassword"
          type="password"
          autocomplete="new-password"
          required
          class="w-full text-sm px-3 py-1.5 border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
        >
      </FormField>
    </form>

    <template #footer>
      <button class="btn-secondary" :disabled="resetting" @click="closeResetModal">
        {{ t('common.cancel') }}
      </button>
      <button class="btn-primary" :disabled="resetting" @click="confirmReset">
        {{ resetting ? t('admin.users.resetPassword.submitting') : t('admin.users.resetPassword.submit') }}
      </button>
    </template>
  </BaseModal>
</template>
