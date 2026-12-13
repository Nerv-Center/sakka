<script setup lang="ts">
/**
 * Scope-aware members surface — the single membership-management surface. One
 * component drives both the house "Users" roster (scope = null → the global
 * account roster: SYSTEM role admin/user, identity origin, filters; delegated
 * to UsersPage, which already owns that view) and a space's Members tab
 * (scope = that space → the per-space roster: reader/author/editor/space-admin
 * roles, with inline role edit, remove, and add-by-username). Mirrors the
 * PostsPanel scope-prop pattern. /admin/users renders this via MembersPage
 * (house, scope=null); /s/:space/admin/members renders it via SpaceView
 * (space scope).
 *
 * Space roster source = listSpaceMembers (usernames resolved, gated to space
 * writers — which includes space-admins). The roster includes the caller, so
 * the header count matches the rows. The viewer's own row is marked and offers
 * no role change or removal: the server does not stop a space admin from
 * demoting or removing themselves, so the UI does not offer it. Role
 * mutations use the system-admin permission endpoints (setSpacePermission /
 * deleteSpacePermission), which are gated require_space_admin (system admin OR
 * this space's space-admin) — the same gate the nav uses to show this tab.
 */
import { ref, computed, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import UsersPage from '@/pages/UsersPage.vue'
import {
  listSpaceMembers, inviteSpaceMember, setSpacePermission, deleteSpacePermission,
  type SpaceMember,
} from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { useAuth } from '@/composables/useAuth'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useMembersI18n } from '@/composables/useMembersI18n'
import { useRoleLabel } from '@/composables/useRoleLabel'
import BaseModal from '@/components/ui/BaseModal.vue'
import DataTable from '@/components/ui/DataTable.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ scope: SpaceInfo | null }>()
const { t } = useI18n()
const { t: lt } = useMembersI18n()
const roleLabel = useRoleLabel()
const { user, ensureLoaded } = useAuth()

// The four per-space roles, low → high. Same list the backend validates.
const ROLES = ['reader', 'author', 'editor', 'space-admin'] as const
const roleOptions = computed(() => ROLES.map(value => ({ value, label: roleLabel(value) })))

const members = ref<SpaceMember[]>([])
const error = ref('')
// The count shows only for a list that loaded; "0 members" while loading or after a failure would be wrong.
const loaded = ref(false)
// Row actions wait for a known signed-in user (a failed /auth/me leaves it null), so the viewer's own row never offers them.
const viewerKnown = ref(false)

function isViewer(m: SpaceMember) {
  return user.value != null && m.user_id === user.value.id
}
function canManage(m: SpaceMember) {
  return viewerKnown.value && user.value != null && !isViewer(m)
}

async function load() {
  if (!props.scope) return
  error.value = ''
  loaded.value = false
  try {
    members.value = await listSpaceMembers(props.scope.slug)
    loaded.value = true
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.panels.membersSurface.loadError'))
  }
}
async function loadViewer() {
  await ensureLoaded()
  viewerKnown.value = true
}
onMounted(() => Promise.all([loadViewer(), load()]))

const columns: ColumnDef[] = [
  { key: 'username', label: t('kanri.panels.membersSurface.columnMember'), sortable: true },
  { key: 'role', label: t('kanri.panels.membersSurface.columnRole'), sortable: true },
  { key: '_actions', label: '', sortable: false },
]

const rows = computed(() => members.value)
const table = useDataTable<SpaceMember>({
  rows,
  columns,
  keyFn: m => String(m.user_id),
  searchFields: ['username', 'role'],
  defaultSort: { column: 'username', direction: 'asc' },
  pageSize: 25,
})

function roleBadgeVariant(role: string): string {
  const map: Record<string, string> = {
    'reader': 'gray', 'author': 'indigo', 'editor': 'blue', 'space-admin': 'red',
  }
  return map[role] ?? 'gray'
}

async function changeRole(m: SpaceMember, newRole: string) {
  if (!props.scope || !newRole || newRole === m.role) return
  error.value = ''
  try {
    const updated = await setSpacePermission(props.scope.slug, m.user_id, newRole)
    const idx = members.value.findIndex(x => x.user_id === m.user_id)
    if (idx !== -1) members.value[idx] = { ...members.value[idx]!, role: updated.role }
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.panels.membersSurface.roleUpdateError', { username: m.username }))
  }
}

async function remove(m: SpaceMember) {
  if (!props.scope) return
  error.value = ''
  try {
    await deleteSpacePermission(props.scope.slug, m.user_id)
    members.value = members.value.filter(x => x.user_id !== m.user_id)
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.panels.membersSurface.removeError', { username: m.username }))
  }
}

// --- Add member dialog ---
const addOpen = ref(false)
const adding = ref(false)
const addError = ref('')
const inviteUsername = ref('')
const inviteRole = ref('author')

function openAdd() {
  inviteUsername.value = ''
  inviteRole.value = 'author'
  addError.value = ''
  addOpen.value = true
}

function closeAdd() {
  addOpen.value = false
}

async function invite() {
  if (!props.scope || adding.value) return
  const name = inviteUsername.value.trim()
  if (!name) return
  addError.value = ''
  adding.value = true
  try {
    members.value = await inviteSpaceMember(props.scope.slug, name, inviteRole.value)
    addOpen.value = false
  } catch (e) {
    addError.value = toErrorMessage(e, t('kanri.panels.membersSurface.inviteError', { name }))
  } finally {
    adding.value = false
  }
}
</script>

<template>
  <!-- Instance scope: the global account roster lives in UsersPage already. -->
  <UsersPage v-if="!scope" />

  <!-- Space scope: the per-space membership roster. -->
  <div v-else class="flex flex-col h-full min-h-0 min-w-0">
    <PageHeader :title="t('kanri.panels.membersSurface.title')" :count="loaded ? lt('count', members.length) : undefined">
      <template #actions>
        <button type="button" class="btn-primary flex items-center gap-1.5 shrink-0 whitespace-nowrap" @click="openAdd">
          <div class="i-carbon-add text-sm" aria-hidden="true" />
          {{ lt('addMember') }}
        </button>
      </template>
    </PageHeader>

    <div class="flex-1 min-h-0 min-w-0 overflow-y-auto p-4 sm:p-8">
      <div v-if="error" data-testid="members-error" class="mb-3">
        <ErrorBanner :message="error" :dismissible="false" />
      </div>

      <div data-testid="members-roster">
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
          <template #row="{ row }">
            <td class="px-4 py-2.5">
              <span class="flex items-center gap-2">
                <span class="font-medium text-admin-fg">{{ row.username }}</span>
                <Badge v-if="isViewer(row)" variant="gray" size="xs">{{ lt('you') }}</Badge>
              </span>
            </td>
            <td class="px-4 py-2.5">
              <Badge :variant="roleBadgeVariant(row.role)" size="xs">{{ roleLabel(row.role) }}</Badge>
            </td>
            <td class="px-4 py-2.5 text-right">
              <div v-if="canManage(row)" class="flex items-center justify-end gap-2">
                <OptionSelect
                  :model-value="row.role"
                  :options="roleOptions"
                  :aria-label="t('kanri.panels.membersSurface.columnRole')"
                  :placeholder="t('kanri.panels.membersSurface.columnRole')"
                  :clearable="false"
                  size="sm"
                  :data-testid="`role-select-${row.user_id}`"
                  @update:model-value="value => changeRole(row, value)"
                />
                <button
                  class="text-admin-muted hover:text-admin-danger-text hover:bg-admin-danger-soft text-xs px-1.5 py-0.5 rounded"
                  :data-testid="`remove-${row.user_id}`"
                  :aria-label="t('kanri.panels.membersSurface.removeAriaLabel', { username: row.username })"
                  @click="remove(row)"
                >{{ t('kanri.panels.membersSurface.removeButton') }}</button>
              </div>
            </td>
          </template>

          <template #card="{ row }">
            <div class="flex items-center justify-between gap-2 mb-1.5">
              <span class="flex items-center gap-2 min-w-0">
                <span class="font-medium text-sm text-admin-fg truncate">{{ row.username }}</span>
                <Badge v-if="isViewer(row)" class="shrink-0" variant="gray" size="xs">{{ lt('you') }}</Badge>
              </span>
              <Badge class="shrink-0" :variant="roleBadgeVariant(row.role)" size="xs">{{ roleLabel(row.role) }}</Badge>
            </div>
            <div v-if="canManage(row)" class="flex items-center gap-2 mt-2.5 pt-2 border-t border-admin-border">
              <OptionSelect
                :model-value="row.role"
                :options="roleOptions"
                :aria-label="t('kanri.panels.membersSurface.columnRole')"
                :placeholder="t('kanri.panels.membersSurface.columnRole')"
                :clearable="false"
                size="sm"
                :data-testid="`role-select-${row.user_id}`"
                @update:model-value="value => changeRole(row, value)"
              />
              <div class="flex-1" />
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-admin-danger-soft text-admin-danger-text border-none cursor-pointer"
                :data-testid="`remove-${row.user_id}`"
                :aria-label="t('kanri.panels.membersSurface.removeAriaLabel', { username: row.username })"
                @click="remove(row)"
              >{{ t('kanri.panels.membersSurface.removeButton') }}</button>
            </div>
          </template>

          <template #empty>
            <EmptyState compact>{{ t('kanri.panels.membersSurface.noMembers') }}</EmptyState>
          </template>
        </DataTable>
      </div>
    </div>

    <BaseModal
      v-if="addOpen"
      :title="lt('addMember')"
      width="400px"
      initial-focus="[data-testid='invite-username']"
      :dismissible="!adding"
      @close="closeAdd"
    >
      <div class="px-5 py-4 space-y-3">
        <ErrorBanner v-if="addError" :message="addError" @dismiss="addError = ''" />
        <input
          v-model="inviteUsername"
          type="text"
          class="input-base member-add-field"
          :aria-label="t('kanri.panels.membersSurface.columnMember')"
          :placeholder="t('kanri.panels.membersSurface.invitePlaceholder')"
          :disabled="adding"
          data-testid="invite-username"
          @keydown.enter.prevent="invite"
        />
        <OptionSelect
          v-model="inviteRole"
          :options="roleOptions"
          :aria-label="t('kanri.panels.membersSurface.columnRole')"
          :placeholder="t('kanri.panels.membersSurface.columnRole')"
          :clearable="false"
          :disabled="adding"
          size="lg"
          class="member-add-role"
          data-testid="invite-role"
        />
      </div>
      <template #footer>
        <button type="button" class="btn-secondary member-add-button" :disabled="adding" @click="closeAdd">{{ t('common.cancel') }}</button>
        <button
          type="button"
          class="btn-primary member-add-button"
          data-testid="invite-add"
          :disabled="adding || !inviteUsername.trim()"
          @click="invite"
        >{{ t('kanri.panels.membersSurface.addButton') }}</button>
      </template>
    </BaseModal>
  </div>
</template>

<style scoped>
/* Phones: touch-sized controls, and 16px text so focusing the field does not zoom the page. */
@media (max-width: 600px) {
  .member-add-field, .member-add-role :deep(.select-trigger), .member-add-button { min-height: 44px; }
  .member-add-field, .member-add-role :deep(.select-trigger) { font-size: 16px; }
}
</style>
