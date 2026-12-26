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
import DateFilterSelect from '@/components/ui/DateFilterSelect.vue'
import UploadUsageCell from '@/components/users/UploadUsageCell.vue'
import UploadAllowanceDialog from '@/components/users/UploadAllowanceDialog.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useRoleLabel } from '@/composables/useRoleLabel'
import { useUsersI18n } from '@/composables/useUsersI18n'
import { useTableFilters } from '@/composables/useTableFilters'
import { useDateFilter } from '@/composables/useDateFilter'
import { updateUserRole, deleteUser } from '@/api/client'
import { HttpError, SignedOutError } from '@/api/http-error'
import { getUserList, setUserDisabled } from '@/api/users'
import type { UploadAllowance, UserEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import { systemRoleBadgeVariant } from '@/utils/roleBadge'
import { useUiDates } from '@/composables/useUiDates'

const { t } = useI18n()
const { t: lt } = useUsersI18n()
const { date: formatDate, dateTime } = useUiDates()
const roleLabel = useRoleLabel()

const users = ref<UserEntry[]>([])
/** The site default upload allowance in bytes; null when there is none. */
const defaultAllowanceBytes = ref<number | null>(null)
const error = ref('')

const { loading } = usePageLoad(async () => {
  const list = await getUserList()
  users.value = list.users
  defaultAllowanceBytes.value = list.default_upload_allowance_bytes ?? null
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
  const opts = [{ value: 'local', label: 'Local' }]
  for (const p of [...providers].sort()) opts.push({ value: p, label: p })
  return opts
})

const dateFilter = useDateFilter([
  { value: '7', label: 'Last 7 days', days: 7 },
  { value: '30', label: 'Last 30 days', days: 30 },
  { value: '90', label: 'Last 90 days', days: 90 },
])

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
  { key: 'upload_used_bytes', label: t('pages.usersPage.uploads.column'), sortable: false },
  { key: 'created_at', label: t('common.created'), sortable: true },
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

const pendingDelete = ref<UserEntry | null>(null)
const deleting = ref(false)

const pendingAccess = ref<UserEntry | null>(null)
const savingAccess = ref(false)
const accessError = ref('')

const allowanceFor = ref<UserEntry | null>(null)

function handleAllowanceSaved(allowance: UploadAllowance) {
  const user = allowanceFor.value
  allowanceFor.value = null
  if (!user) return
  const idx = users.value.findIndex(u => u.id === user.id)
  if (idx !== -1) users.value[idx] = { ...users.value[idx]!, upload_allowance: allowance }
}

async function handleRoleChange(user: UserEntry, newRole: string) {
  if (newRole === user.role) return
  try {
    const updated = await updateUserRole(user.id, newRole)
    const row = users.value.find(u => u.id === updated.id)
    if (row) {
      row.role = updated.role
      row.can_change_access = updated.can_change_access
      row.updated_at = updated.updated_at
    }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not update role. Try again.')
  }
}

function openAccessConfirmation(user: UserEntry) {
  accessError.value = ''
  pendingAccess.value = user
}

function cancelAccessConfirmation() {
  if (!savingAccess.value) pendingAccess.value = null
}

async function confirmAccessChange() {
  const user = pendingAccess.value
  if (!user || savingAccess.value) return

  const disabled = !user.disabled
  savingAccess.value = true
  accessError.value = ''
  try {
    const updated = await setUserDisabled(user.id, disabled)
    const row = users.value.find(u => u.id === user.id)
    if (updated.id !== user.id) throw new Error('Unexpected account in access response')
    if (row) row.disabled = updated.disabled
    pendingAccess.value = null
  } catch (e: unknown) {
    const refusal = e instanceof HttpError || e instanceof SignedOutError ? e : null
    accessError.value = toErrorMessage(refusal, lt(disabled ? 'access.disableError' : 'access.enableError'))
  } finally {
    savingAccess.value = false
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
    error.value = toErrorMessage(e, 'Could not delete user. Try again.')
  } finally {
    deleting.value = false
  }
}
</script>

<template>
  <PageHeader :title="t('kanri.shell.nav.views.users')" :count="t('pages.usersPage.count', { n: users.length })" />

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
              <DateFilterSelect :filter="dateFilter" placeholder="Joined" range-label="Custom range" icon="i-carbon-calendar" />
            </template>
            <template #actions>
              <router-link :to="{ name: 'admin-invitations' }" class="btn-primary text-xs">
                <i class="i-carbon-send-alt mr-1" />Invite user
              </router-link>
            </template>
          </DataTableToolbar>
        </template>

        <template #row="{ row }">
          <td class="px-4 py-2.5">
            <div class="flex flex-wrap items-center gap-2">
              <div class="font-medium text-admin-fg max-w-[200px] [overflow-wrap:anywhere]">{{ row.username }}</div>
              <Badge v-if="row.disabled" class="shrink-0" variant="warning" size="xs">{{ lt('access.disabled') }}</Badge>
            </div>
            <div v-if="row.display_name" class="text-xs text-admin-muted">{{ row.display_name }}</div>
          </td>
          <td class="px-4 py-2.5">
            <Badge :variant="systemRoleBadgeVariant(row.role)" size="xs">{{ roleLabel(row.role) }}</Badge>
          </td>
          <td class="px-4 py-2.5 text-admin-muted">{{ row.email ?? '—' }}</td>
          <td class="px-4 py-2.5">
            <div class="flex items-center gap-1">
              <Badge variant="gray" size="xs">Local</Badge>
              <Badge v-for="p in row.providers" :key="p" variant="indigo" size="xs">{{ p }}</Badge>
            </div>
          </td>
          <td class="px-4 py-2.5">
            <UploadUsageCell
              :used-bytes="row.upload_used_bytes"
              :allowance="row.upload_allowance"
              :role="row.role"
              :default-allowance-bytes="defaultAllowanceBytes"
            />
          </td>
          <td class="px-4 py-2.5 text-admin-muted" :title="dateTime(row.created_at)">{{ formatDate(row.created_at) }}</td>
          <td class="px-4 py-2.5 text-right">
            <div class="flex items-center justify-end gap-2">
              <OptionSelect
                :model-value="row.role"
                :options="roleOptions"
                :aria-label="lt('role')"
                :placeholder="lt('role')"
                :clearable="false"
                size="sm"
                @update:model-value="value => handleRoleChange(row, value)"
              />
              <IconButton
                icon="i-carbon-data-base"
                :label="t('pages.usersPage.uploads.action')"
                @click="allowanceFor = row"
              />
              <IconButton
                v-if="row.can_change_access"
                :icon="row.disabled ? 'i-carbon-unlocked' : 'i-carbon-locked'"
                :label="lt(row.disabled ? 'access.enableUser' : 'access.disableUser', { username: row.username })"
                :title="lt(row.disabled ? 'access.enableTitle' : 'access.disableTitle')"
                @click="openAccessConfirmation(row)"
              />
              <IconButton
                icon="i-carbon-trash-can"
                :label="lt('deleteUser', { username: row.username })"
                variant="danger"
                @click="pendingDelete = row"
              />
            </div>
          </td>
        </template>

        <template #card="{ row }">
          <div class="flex items-center justify-between gap-2 mb-1.5">
            <div class="min-w-0">
              <div class="flex items-center gap-2 min-w-0">
                <div class="font-medium text-sm text-admin-fg truncate">{{ row.username }}</div>
                <Badge v-if="row.disabled" class="shrink-0" variant="warning" size="xs">{{ lt('access.disabled') }}</Badge>
              </div>
              <div v-if="row.display_name" class="text-xs text-admin-muted truncate">{{ row.display_name }}</div>
            </div>
            <Badge class="shrink-0" :variant="systemRoleBadgeVariant(row.role)" size="xs">{{ roleLabel(row.role) }}</Badge>
          </div>
          <div class="data-card-field">
            <span class="data-card-label">Email</span>
            <span class="data-card-value">{{ row.email ?? '—' }}</span>
            <span class="data-card-label">Origin</span>
            <span class="data-card-value">
              <span class="flex items-center gap-1">
                <Badge variant="gray" size="xs">Local</Badge>
                <Badge v-for="p in row.providers" :key="p" variant="indigo" size="xs">{{ p }}</Badge>
              </span>
            </span>
            <span class="data-card-label">{{ t('pages.usersPage.uploads.column') }}</span>
            <span class="data-card-value">
              <UploadUsageCell
                :used-bytes="row.upload_used_bytes"
                :allowance="row.upload_allowance"
                :role="row.role"
                :default-allowance-bytes="defaultAllowanceBytes"
              />
            </span>
            <span class="data-card-label">{{ t('common.created') }}</span>
            <span class="data-card-value" :title="dateTime(row.created_at)">{{ formatDate(row.created_at) }}</span>
          </div>
          <div class="mt-2.5 pt-2 border-t border-admin-border">
            <OptionSelect
              :model-value="row.role"
              :options="roleOptions"
              :aria-label="lt('role')"
              :placeholder="lt('role')"
              :clearable="false"
              size="sm"
              @click.stop
              @update:model-value="value => handleRoleChange(row, value)"
            />
            <div class="flex flex-wrap gap-2 mt-2">
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-admin-accent-soft text-admin-fg border border-admin-border cursor-pointer"
                @click.stop="allowanceFor = row"
              >{{ t('pages.usersPage.uploads.action') }}</button>
              <button
                v-if="row.can_change_access"
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1 text-xs rounded-md bg-admin-accent-soft text-admin-fg border border-admin-border cursor-pointer"
                :aria-label="lt(row.disabled ? 'access.enableUser' : 'access.disableUser', { username: row.username })"
                @click.stop="openAccessConfirmation(row)"
              >
                <span :class="row.disabled ? 'i-carbon-unlocked' : 'i-carbon-locked'" class="text-sm" aria-hidden="true" />
                {{ lt(row.disabled ? 'access.enable' : 'access.disable') }}
              </button>
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-admin-danger-soft text-admin-danger-text border-none cursor-pointer hover:ring-1 hover:ring-inset hover:ring-current"
                @click.stop="pendingDelete = row"
              >{{ t('common.delete') }}</button>
            </div>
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

  <UploadAllowanceDialog
    v-if="allowanceFor"
    :user="allowanceFor"
    :default-allowance-bytes="defaultAllowanceBytes"
    @saved="handleAllowanceSaved"
    @close="allowanceFor = null"
  />

  <ConfirmModal
    v-if="pendingAccess"
    :title="lt(pendingAccess.disabled ? 'access.enableTitle' : 'access.disableTitle')"
    :subject="{ name: pendingAccess.username }"
    :details="pendingAccess.disabled
      ? [lt('access.enableSignIn'), lt('access.enableTokens')]
      : [lt('access.disableSignOut'), lt('access.disableRevoke')]"
    :confirm-label="lt(pendingAccess.disabled ? 'access.enable' : 'access.disable')"
    :variant="pendingAccess.disabled ? 'primary' : 'danger'"
    :loading="savingAccess"
    :dismissible="!savingAccess"
    @confirm="confirmAccessChange"
    @cancel="cancelAccessConfirmation"
  >
    <template #content>
      <div v-if="accessError" role="alert" class="mt-3 px-4 py-3 rounded-lg bg-admin-danger-soft text-admin-danger-text text-sm">
        {{ accessError }}
      </div>
    </template>
  </ConfirmModal>

  <ConfirmModal
    v-if="pendingDelete"
    title="Delete user"
    :message="`Permanently delete &quot;${pendingDelete.username}&quot;? This cannot be undone.`"
    confirm-label="Delete"
    :loading="deleting"
    @confirm="confirmDelete"
    @cancel="pendingDelete = null"
  />

</template>
