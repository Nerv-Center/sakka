<script setup lang="ts">
/**
 * Scope-aware members surface — the single membership-management surface. One
 * component drives both the house "Users" roster (scope = null → the global
 * account roster: SYSTEM role admin/user, identity origin, filters; delegated
 * to UsersPage, which already owns that view) and a space's Members tab
 * (scope = that space → the per-space roster: reader/author/editor/space-admin
 * roles, with inline role edit, remove, and invite-by-username). Mirrors the
 * PostsPanel scope-prop pattern. /admin/users renders this via MembersPage
 * (house, scope=null); /s/:space/admin/members renders it via SpaceView
 * (space scope).
 *
 * Space roster source = listSpaceMembers (usernames resolved, gated to
 * space writers — which includes space-admins — and excludes the caller
 * server-side; you cannot change your own role and lock yourself out). Role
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
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import DataTable from '@/components/ui/DataTable.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ scope: SpaceInfo | null }>()
const { t } = useI18n()

// The four per-space roles, low → high. Same list the backend validates.
const ROLES = ['reader', 'author', 'editor', 'space-admin'] as const

const members = ref<SpaceMember[]>([])
const error = ref('')

// --- Invite form ---
const inviteUsername = ref('')
const inviteRole = ref('author')

async function load() {
  if (!props.scope) return
  error.value = ''
  try {
    members.value = await listSpaceMembers(props.scope.slug)
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.panels.membersSurface.loadError'))
  }
}
onMounted(load)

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
  if (!props.scope || newRole === m.role) return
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

async function invite() {
  if (!props.scope) return
  const name = inviteUsername.value.trim()
  if (!name) return
  error.value = ''
  try {
    members.value = await inviteSpaceMember(props.scope.slug, name, inviteRole.value)
    inviteUsername.value = ''
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.panels.membersSurface.inviteError', { name }))
  }
}
</script>

<template>
  <!-- Instance scope: the global account roster lives in UsersPage already. -->
  <UsersPage v-if="!scope" />

  <!-- Space scope: the per-space membership roster. -->
  <div v-else class="members">
    <div class="members-head">
      <h2 class="members-title" data-testid="members-title">{{ t('kanri.panels.membersSurface.title') }}</h2>
      <p class="members-sub">{{ scope.name }} · {{ members.length }} {{ members.length === 1 ? t('kanri.panels.membersSurface.member') : t('kanri.panels.membersSurface.members') }}</p>
    </div>

    <div class="invite-row">
      <input
        v-model="inviteUsername"
        type="text"
        :placeholder="t('kanri.panels.membersSurface.invitePlaceholder')"
        data-testid="invite-username"
        class="invite-input"
        @keydown.enter.prevent="invite"
      />
      <select v-model="inviteRole" data-testid="invite-role" class="invite-select">
        <option v-for="r in ROLES" :key="r" :value="r">{{ r }}</option>
      </select>
      <button
        class="invite-btn"
        data-testid="invite-add"
        :disabled="!inviteUsername.trim()"
        @click="invite"
      ><span class="i-carbon-add"></span> {{ t('kanri.panels.membersSurface.addButton') }}</button>
    </div>

    <p class="invite-note">{{ t('kanri.panels.membersSurface.inviteNote') }}</p>

    <div v-if="error" data-testid="members-error">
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
            <span class="font-medium text-admin-fg">{{ row.username }}</span>
          </td>
          <td class="px-4 py-2.5">
            <Badge :variant="roleBadgeVariant(row.role)" size="xs">{{ row.role }}</Badge>
          </td>
          <td class="px-4 py-2.5 text-right">
            <div class="flex items-center justify-end gap-2">
              <select
                :value="row.role"
                :data-testid="`role-select-${row.user_id}`"
                class="text-xs border border-admin-border rounded px-1.5 py-0.5 bg-admin-surface"
                @change="changeRole(row, ($event.target as HTMLSelectElement).value)"
              >
                <option v-for="r in ROLES" :key="r" :value="r">{{ r }}</option>
              </select>
              <button
                class="text-admin-muted hover:text-red-500 text-xs"
                :data-testid="`remove-${row.user_id}`"
                :aria-label="t('kanri.panels.membersSurface.removeAriaLabel', { username: row.username })"
                @click="remove(row)"
              >{{ t('kanri.panels.membersSurface.removeButton') }}</button>
            </div>
          </td>
        </template>

        <template #card="{ row }">
          <div class="flex items-center justify-between mb-1.5">
            <span class="font-medium text-sm text-admin-fg">{{ row.username }}</span>
            <Badge :variant="roleBadgeVariant(row.role)" size="xs">{{ row.role }}</Badge>
          </div>
          <div class="flex gap-2 mt-2.5 pt-2 border-t border-admin-border">
            <select
              :value="row.role"
              :data-testid="`role-select-${row.user_id}`"
              class="flex-1 text-xs border border-admin-border rounded px-1.5 py-1 bg-admin-surface"
              @change="changeRole(row, ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="r in ROLES" :key="r" :value="r">{{ r }}</option>
            </select>
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-red-50 text-red-500 border-none cursor-pointer"
              :data-testid="`remove-${row.user_id}`"
              @click="remove(row)"
            >{{ t('kanri.panels.membersSurface.removeButton') }}</button>
          </div>
        </template>

        <template #empty>
          <EmptyState icon="i-carbon-user-multiple">{{ t('kanri.panels.membersSurface.noMembers') }}</EmptyState>
        </template>
      </DataTable>
    </div>
  </div>
</template>

<style scoped>
.members { padding: 22px 28px; max-width: 880px; }
.members-head { margin-bottom: 16px; }
.members-title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; color: var(--admin-fg); }
.members-sub { font-size: 12px; color: var(--admin-muted); margin-top: 2px; }
/* The row wraps instead of pushing Add past the edge: a text input never
   shrinks below its intrinsic width on its own. */
.invite-row { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }
.invite-input {
  flex: 1 1 14rem; min-width: 0; font-size: 13px; border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 7px 12px; background: var(--admin-surface); color: var(--admin-fg);
}
.invite-input:focus { outline: none; border-color: var(--admin-accent); }
.invite-select {
  font-size: 13px; border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 7px 10px; background: var(--admin-surface); color: var(--admin-fg);
}
.invite-btn {
  display: inline-flex; align-items: center; gap: 6px; background: var(--admin-accent);
  color: var(--admin-accent-fg); border: none; border-radius: 8px; padding: 7px 14px;
  cursor: pointer; font-size: 13px; font-weight: 500;
}
.invite-btn:disabled { opacity: .5; cursor: not-allowed; }
.invite-note { font-size: 12px; color: var(--admin-muted); margin: 0 0 14px; line-height: 1.6; }
/* Phone: the username field on its own row, the role select and Add below it. */
@media (max-width: 600px) {
  .invite-input { flex-basis: 100%; }
  .invite-select { flex: 1 1 0; min-width: 0; }
  .invite-input, .invite-select, .invite-btn { min-height: 44px; }
  .invite-input, .invite-select { font-size: 16px; }
}
</style>
