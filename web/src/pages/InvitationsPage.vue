<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { toErrorMessage } from '@/utils/error'
import { listInvitations, createInvitation, updateInvitation, revokeInvitation, purgeExpiredInvitations, listInvitationThemes } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import type { InvitationEntry, StatusCounts, CreateInvitationResponse, CreateInvitationPayload, ThemeInfo } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import IconButton from '@/components/ui/IconButton.vue'

const allInvitations = ref<InvitationEntry[]>([])
const counts = ref<StatusCounts>({ active: 0, used: 0, expired: 0 })
const themes = ref<ThemeInfo[]>([])
const error = ref('')

const showCreate = ref(true)
const creating = ref(false)
const created = ref<CreateInvitationResponse & { url: string } | null>(null)
const selectedInvitation = ref<InvitationEntry | null>(null)

/** URLs for recently created invitations (keyed by token_hash). These only
 *  exist in memory for the current session — the raw token is never stored. */
const createdUrls = new Map<string, string>()

/** Right panel mode: 'create' form or 'detail' view */
const panelMode = ref<'create' | 'detail'>('create')

// ── Edit mode state ──
const editing = ref(false)
const editForm = ref({ role: '', scope_type: '', scope_value: '', max_uses: 1, theme: '', message: '' })
const editSaving = ref(false)

function startEdit() {
  if (!selectedInvitation.value) return
  const inv = selectedInvitation.value
  editForm.value = {
    role: inv.role,
    scope_type: inv.scope_type,
    scope_value: inv.scope_value ?? '',
    max_uses: inv.max_uses,
    theme: inv.theme ?? '',
    message: inv.message ?? '',
  }
  editing.value = true
}

function cancelEdit() {
  editing.value = false
}

async function saveEdit() {
  if (!selectedInvitation.value) return
  editSaving.value = true
  try {
    const f = editForm.value
    const updated = await updateInvitation(selectedInvitation.value.token_hash, {
      role: f.role,
      scope_type: f.scope_type,
      scope_value: f.scope_value || undefined,
      max_uses: f.max_uses,
      theme: f.theme || undefined,
      message: f.message || undefined,
    })
    // Update in the list
    const idx = allInvitations.value.findIndex(i => i.token_hash === updated.token_hash)
    if (idx !== -1) allInvitations.value[idx] = updated
    selectedInvitation.value = updated
    editing.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update invitation')
  } finally {
    editSaving.value = false
  }
}

function selectInvitation(inv: InvitationEntry) {
  selectedInvitation.value = inv
  editing.value = false
  panelMode.value = 'detail'
  showCreate.value = true
}

function backToCreate() {
  selectedInvitation.value = null
  panelMode.value = 'create'
}


const formType = ref<'url' | 'email' | 'oauth'>('url')
const formIdentityValue = ref('')
const formRole = ref('author')
const formScopeType = ref('site')
const formScopeValue = ref('')
const formMaxUses = ref(1)
const formTheme = ref('')
const formMessage = ref('')
const showAdvanced = ref(false)

const activeTab = ref<'all' | 'active' | 'used' | 'expired'>('all')

const { loading } = usePageLoad(async () => {
  const [invResp, themeList] = await Promise.all([
    listInvitations(),
    listInvitationThemes(),
  ])
  allInvitations.value = invResp.invitations
  counts.value = invResp.counts
  themes.value = themeList
}, error)

// Tab filter
const tabFiltered = computed(() => {
  const now = Date.now() / 1000
  return allInvitations.value.filter(inv => {
    if (activeTab.value === 'active') return inv.use_count < inv.max_uses && inv.expires_at > now
    if (activeTab.value === 'used') return inv.use_count >= inv.max_uses
    if (activeTab.value === 'expired') return inv.expires_at <= now && inv.use_count < inv.max_uses
    return true
  })
})

// DataTable
const columns: ColumnDef[] = [
  { key: 'identity_value', label: 'Recipient', sortable: true },
  { key: 'role', label: 'Role', sortable: true },
  { key: 'scope_type', label: 'Scope', sortable: true },
  { key: 'status', label: 'Status', sortable: false },
  { key: 'use_count', label: 'Uses', sortable: true },
  { key: 'expires_at', label: 'Expires', sortable: true },
  { key: '_actions', label: '', sortable: false },
]

const table = useDataTable<InvitationEntry>({
  rows: tabFiltered,
  columns,
  keyFn: r => r.token_hash,
  searchFields: ['identity_value', 'email', 'token_hash', 'role', 'scope_type', 'scope_value'],
  defaultSort: { column: 'expires_at', direction: 'desc' },
  pageSize: 50,
})

// Reset page when tab changes
watch(activeTab, () => table.goToPage(0))

function resetForm() {
  formType.value = 'url'
  formIdentityValue.value = ''
  formRole.value = 'author'
  formScopeType.value = 'site'
  formScopeValue.value = ''
  formMaxUses.value = 1
  formTheme.value = ''
  formMessage.value = ''
  showAdvanced.value = false
  created.value = null
}

async function handleCreate() {
  error.value = ''
  creating.value = true
  created.value = null
  try {
    const payload: CreateInvitationPayload = {
      role: formRole.value,
      scope_type: formScopeType.value,
      max_uses: formMaxUses.value,
    }
    if (formType.value === 'email') {
      payload.identity_type = 'email'
      payload.identity_value = formIdentityValue.value.trim()
      payload.email = formIdentityValue.value.trim()
    } else if (formType.value === 'oauth') {
      payload.identity_type = 'oauth'
      payload.identity_value = formIdentityValue.value.trim()
    }
    if (formScopeType.value !== 'site' && formScopeValue.value.trim()) {
      payload.scope_value = formScopeValue.value.trim()
    }
    if (formTheme.value) payload.theme = formTheme.value
    if (formMessage.value.trim()) payload.message = formMessage.value.trim()

    const resp = await createInvitation(payload)
    const url = `${window.location.origin}/invite/${encodeURIComponent(resp.token)}`
    created.value = { ...resp, url }
    createdUrls.set(resp.token_hash, url)

    const listResp = await listInvitations()
    allInvitations.value = listResp.invitations
    counts.value = listResp.counts
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to create invitation')
  } finally {
    creating.value = false
  }
}

async function handleRevoke(tokenHash: string) {
  error.value = ''
  try {
    await revokeInvitation(tokenHash)
    allInvitations.value = allInvitations.value.filter(i => i.token_hash !== tokenHash)
    counts.value = { ...counts.value, active: Math.max(0, counts.value.active - 1) }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to revoke invitation')
  }
}

async function handlePurge() {
  error.value = ''
  try {
    await purgeExpiredInvitations()
    const resp = await listInvitations()
    allInvitations.value = resp.invitations
    counts.value = resp.counts
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to purge')
  }
}

function isActive(inv: InvitationEntry) {
  return inv.use_count < inv.max_uses && inv.expires_at * 1000 > Date.now()
}

function statusVariant(inv: InvitationEntry): string {
  if (inv.use_count >= inv.max_uses) return 'published'
  if (inv.expires_at * 1000 <= Date.now()) return 'unlisted'
  return 'indigo'
}

function statusLabel(inv: InvitationEntry): string {
  if (inv.use_count >= inv.max_uses) return 'used'
  if (inv.expires_at * 1000 <= Date.now()) return 'expired'
  return 'active'
}

function formatRelative(ts: number) {
  const diff = ts * 1000 - Date.now()
  if (diff < 0) return 'expired'
  const days = Math.floor(diff / 86400000)
  const hours = Math.floor((diff % 86400000) / 3600000)
  if (days > 0) return `${days}d ${hours}h`
  return `${hours}h`
}

function formatDate(ts: number) {
  return new Date(ts * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })
}

function copyUrl() {
  if (created.value) navigator.clipboard.writeText(created.value.url)
}
</script>

<template>
  <div class="flex h-full">
    <!-- Left: Invitation list -->
    <div class="flex-1 flex flex-col min-w-0 border-r border-gray-200">
      <!-- Header -->
      <div class="px-6 py-4 border-b border-gray-200 flex items-center gap-3 shrink-0 bg-white">
        <h1 class="text-lg font-semibold text-gray-900">Invitations</h1>
        <span class="text-xs text-gray-400">
          {{ counts.active }} active · {{ counts.used }} used · {{ counts.expired }} expired
        </span>
        <div class="flex-1" />
        <button
          :class="showCreate ? 'btn-secondary' : 'btn-primary'"
          class="flex items-center gap-1.5"
          @click="showCreate = !showCreate; if (!showCreate) resetForm()"
        >
          <div :class="showCreate ? 'i-carbon-close' : 'i-carbon-add'" class="text-sm" />
          {{ showCreate ? 'Close' : 'New' }}
        </button>
      </div>

      <!-- Tabs + search -->
      <div class="flex items-center gap-3 px-6 py-2.5 border-b border-gray-200 bg-white shrink-0">
        <div class="tab-group">
          <button
            v-for="tab in [
              { key: 'all', label: 'All' },
              { key: 'active', label: 'Active', count: counts.active },
              { key: 'used', label: 'Used', count: counts.used },
              { key: 'expired', label: 'Expired', count: counts.expired },
            ]"
            :key="tab.key"
            class="tab-btn"
            :class="activeTab === tab.key && 'tab-btn-active'"
            @click="activeTab = tab.key as any"
          >
            {{ tab.label }}
            <span v-if="tab.count != null" class="text-gray-400 ml-0.5">{{ tab.count }}</span>
          </button>
        </div>

        <div class="flex-1" />

        <!-- Search -->
        <div class="relative">
          <div class="i-carbon-search absolute left-2 top-1/2 -translate-y-1/2 text-xs text-gray-400" />
          <input
            v-model="table.search.value"
            class="input-base pl-7 py-1 text-xs w-44"
            placeholder="Search…"
          />
        </div>

        <!-- Purge -->
        <button
          v-if="counts.expired > 0"
          class="icon-btn"
          title="Purge expired"
          @click="handlePurge"
        >
          <div class="i-carbon-trash-can text-sm" />
        </button>
      </div>

      <!-- Error -->
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" class="mx-4 mt-3" />

      <!-- Table -->
      <div class="flex-1 overflow-y-auto">
        <LoadingPlaceholder v-if="loading" text="Loading..." />

        <DataTable
          v-else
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
            <td class="px-4 py-2.5 cursor-pointer" @click="selectInvitation(row)">
              <div class="flex items-center gap-2">
                <div
                  class="w-6 h-6 rounded flex items-center justify-center shrink-0"
                  :class="isActive(row) ? 'bg-indigo-50' : 'bg-gray-100'"
                >
                  <div
                    :class="[
                      row.identity_type === 'email' ? 'i-carbon-email'
                        : row.identity_type === 'oauth' ? 'i-carbon-locked'
                        : 'i-carbon-link',
                      isActive(row) ? 'text-indigo-500' : 'text-gray-400',
                    ]"
                    class="text-xs"
                  />
                </div>
                <div class="min-w-0">
                  <div class="text-sm text-gray-800 truncate">
                    {{ row.identity_value ?? row.email ?? row.token_hash.slice(0, 12) + '…' }}
                  </div>
                  <div class="text-[10px] text-gray-400">
                    {{ row.identity_type ?? 'URL' }} · {{ formatDate(row.created_at) }}
                  </div>
                </div>
              </div>
            </td>
            <td class="px-4 py-2.5">
              <span class="text-xs text-gray-600">{{ row.role }}</span>
            </td>
            <td class="px-4 py-2.5">
              <span class="text-xs text-gray-500">
                {{ row.scope_type }}{{ row.scope_value ? ': ' + row.scope_value : '' }}
              </span>
            </td>
            <td class="px-4 py-2.5">
              <Badge :variant="statusVariant(row)" size="xs">{{ statusLabel(row) }}</Badge>
            </td>
            <td class="px-4 py-2.5 text-xs text-gray-400">
              {{ row.use_count }}/{{ row.max_uses >= 999999 ? '∞' : row.max_uses }}
            </td>
            <td class="px-4 py-2.5 text-xs text-gray-400">
              {{ isActive(row) ? formatRelative(row.expires_at) : formatDate(row.expires_at) }}
            </td>
            <td class="px-4 py-2.5 text-right">
              <IconButton
                v-if="isActive(row)"
                icon="i-carbon-trash-can"
                label="Revoke invitation"
                variant="danger"
                @click="handleRevoke(row.token_hash)"
              />
            </td>
          </template>

          <template #card="{ row }">
            <div class="flex items-center justify-between mb-1.5">
              <div class="flex items-center gap-2">
                <div
                  class="w-6 h-6 rounded flex items-center justify-center shrink-0"
                  :class="isActive(row) ? 'bg-indigo-50' : 'bg-gray-100'"
                >
                  <div
                    :class="[
                      row.identity_type === 'email' ? 'i-carbon-email'
                        : row.identity_type === 'oauth' ? 'i-carbon-locked'
                        : 'i-carbon-link',
                      isActive(row) ? 'text-indigo-500' : 'text-gray-400',
                    ]"
                    class="text-xs"
                  />
                </div>
                <span class="text-sm text-gray-800 truncate">
                  {{ row.identity_value ?? row.email ?? row.token_hash.slice(0, 12) + '…' }}
                </span>
              </div>
              <Badge :variant="statusVariant(row)" size="xs">{{ statusLabel(row) }}</Badge>
            </div>
            <div class="data-card-field">
              <span class="data-card-label">Type</span>
              <span class="data-card-value">{{ row.identity_type ?? 'URL' }}</span>
              <span class="data-card-label">Role</span>
              <span class="data-card-value">{{ row.role }}</span>
              <span class="data-card-label">Scope</span>
              <span class="data-card-value">{{ row.scope_type }}{{ row.scope_value ? ': ' + row.scope_value : '' }}</span>
              <span class="data-card-label">Uses</span>
              <span class="data-card-value">{{ row.use_count }}/{{ row.max_uses >= 999999 ? '\u221E' : row.max_uses }}</span>
              <span class="data-card-label">Expires</span>
              <span class="data-card-value">{{ isActive(row) ? formatRelative(row.expires_at) : formatDate(row.expires_at) }}</span>
            </div>
            <div v-if="isActive(row)" class="flex gap-2 mt-2.5 pt-2 border-t border-gray-100">
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-gray-50 text-gray-600 border-none cursor-pointer hover:bg-gray-100"
                @click.stop="selectInvitation(row)"
              >Details</button>
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-red-50 text-red-500 border-none cursor-pointer hover:bg-red-100"
                @click.stop="handleRevoke(row.token_hash)"
              >Revoke</button>
            </div>
          </template>

          <template #empty>
            <div class="flex flex-col items-center gap-2">
              <div class="i-carbon-email text-2xl text-gray-300" />
              <span class="text-sm text-gray-400">
                {{ activeTab === 'all' ? 'No invitations yet.' : `No ${activeTab} invitations.` }}
              </span>
            </div>
          </template>
        </DataTable>
      </div>
    </div>

    <!-- Right: Panel (create or detail) -->
    <div
      class="bg-white flex flex-col shrink-0 transition-all duration-250 overflow-hidden"
      :class="showCreate ? 'w-96' : 'w-0'"
    >
      <!-- Detail view -->
      <div v-if="showCreate && panelMode === 'detail' && selectedInvitation" class="flex flex-col h-full w-96">
        <div class="px-5 py-4 border-b border-gray-200 shrink-0 flex items-center gap-2">
          <button
            class="icon-btn w-6 h-6 text-xs"
            title="Back to create"
            @click="backToCreate"
          >
            <div class="i-carbon-arrow-left text-sm" />
          </button>
          <div>
            <h2 class="text-sm font-semibold text-gray-900">Invitation details</h2>
            <p class="text-xs text-gray-400 mt-0.5">
              Created {{ formatDate(selectedInvitation.created_at) }}
            </p>
          </div>
        </div>

        <div class="flex-1 overflow-y-auto px-5 py-4 space-y-4">
          <!-- Status -->
          <div class="flex items-center gap-2">
            <Badge :variant="statusVariant(selectedInvitation)" size="xs">{{ statusLabel(selectedInvitation) }}</Badge>
            <span class="text-xs text-gray-400">
              {{ isActive(selectedInvitation) ? formatRelative(selectedInvitation.expires_at) : 'Expired ' + formatDate(selectedInvitation.expires_at) }}
            </span>
          </div>

          <!-- Invite URL (only available for invitations created this session) -->
          <FormField v-if="createdUrls.has(selectedInvitation.token_hash)" label="Invite link">
            <div class="flex items-center gap-2">
              <code class="flex-1 text-xs bg-gray-50 border border-gray-200 rounded-md px-2 py-1.5 text-gray-600 select-all break-all">{{ createdUrls.get(selectedInvitation.token_hash) }}</code>
              <button
                class="p-1.5 text-gray-400 hover:text-indigo-600 transition-colors shrink-0"
                title="Copy link"
                @click="navigator.clipboard.writeText(createdUrls.get(selectedInvitation.token_hash)!)"
              >
                <div class="i-carbon-copy text-sm" />
              </button>
            </div>
          </FormField>
          <FormField v-else-if="!selectedInvitation.identity_type" label="Invite link">
            <p class="text-xs text-gray-400 italic">Link was only shown at creation time</p>
          </FormField>

          <!-- Recipient -->
          <FormField label="Recipient">
            <div class="flex items-center gap-2">
              <div
                class="w-6 h-6 rounded flex items-center justify-center shrink-0"
                :class="isActive(selectedInvitation) ? 'bg-indigo-50' : 'bg-gray-100'"
              >
                <div
                  :class="[
                    selectedInvitation.identity_type === 'email' ? 'i-carbon-email'
                      : selectedInvitation.identity_type === 'oauth' ? 'i-carbon-locked'
                      : 'i-carbon-link',
                    isActive(selectedInvitation) ? 'text-indigo-500' : 'text-gray-400',
                  ]"
                  class="text-xs"
                />
              </div>
              <div class="text-sm text-gray-700">
                {{ selectedInvitation.identity_value ?? selectedInvitation.email ?? 'URL-based (anonymous)' }}
              </div>
            </div>
          </FormField>

          <!-- Role -->
          <FormField label="Role">
            <template v-if="editing">
              <select v-model="editForm.role" class="input-base text-sm">
                <option v-for="r in ['admin', 'moderator', 'editor', 'author', 'viewer']" :key="r" :value="r">{{ r }}</option>
              </select>
            </template>
            <span v-else class="text-sm text-gray-700 capitalize">{{ selectedInvitation.role }}</span>
          </FormField>

          <!-- Scope -->
          <FormField label="Access scope">
            <template v-if="editing">
              <div class="flex gap-2">
                <select v-model="editForm.scope_type" class="input-base text-sm flex-1">
                  <option v-for="s in ['site', 'space', 'category', 'post']" :key="s" :value="s">{{ s }}</option>
                </select>
                <input v-if="editForm.scope_type !== 'site'" v-model="editForm.scope_value" class="input-base text-sm flex-1" placeholder="slug" />
              </div>
            </template>
            <span v-else class="text-sm text-gray-700">
              {{ selectedInvitation.scope_type }}{{ selectedInvitation.scope_value ? ': ' + selectedInvitation.scope_value : '' }}
            </span>
          </FormField>

          <!-- Uses -->
          <FormField label="Max uses">
            <template v-if="editing">
              <input v-model.number="editForm.max_uses" type="number" min="1" class="input-base text-sm w-24" />
            </template>
            <span v-else class="text-sm text-gray-700">
              {{ selectedInvitation.use_count }} / {{ selectedInvitation.max_uses >= 999999 ? '∞' : selectedInvitation.max_uses }}
            </span>
          </FormField>

          <!-- Theme -->
          <FormField label="Landing theme">
            <template v-if="editing">
              <select v-model="editForm.theme" class="input-base text-sm">
                <option value="">None</option>
                <option v-for="t in themes" :key="t.id" :value="t.id">{{ t.name }}</option>
              </select>
            </template>
            <span v-else-if="selectedInvitation.theme" class="text-sm text-gray-700 capitalize">{{ selectedInvitation.theme }}</span>
            <span v-else class="text-sm text-gray-400">None</span>
          </FormField>

          <!-- Message -->
          <FormField label="Message">
            <template v-if="editing">
              <textarea v-model="editForm.message" rows="3" class="input-base text-sm" placeholder="Welcome message..." />
            </template>
            <p v-else-if="selectedInvitation.message" class="text-sm text-gray-700 italic">"{{ selectedInvitation.message }}"</p>
            <span v-else class="text-sm text-gray-400">None</span>
          </FormField>

          <!-- Token hash (for reference) -->
          <FormField label="Token hash">
            <code class="text-[10px] text-gray-400 font-mono select-all break-all">{{ selectedInvitation.token_hash }}</code>
          </FormField>
        </div>

        <!-- Actions -->
        <div class="px-5 py-3 border-t border-gray-200 flex gap-2 justify-end shrink-0">
          <template v-if="editing">
            <button class="btn-secondary" @click="cancelEdit">Cancel</button>
            <button class="btn-primary" :disabled="editSaving" @click="saveEdit">
              {{ editSaving ? 'Saving...' : 'Save' }}
            </button>
          </template>
          <template v-else>
            <button class="btn-secondary" @click="backToCreate">
              <div class="i-carbon-add text-xs mr-1 inline-block align-middle" />
              New
            </button>
            <button
              v-if="isActive(selectedInvitation)"
              class="btn-secondary"
              @click="startEdit"
            >Edit</button>
            <button
              v-if="isActive(selectedInvitation)"
              class="btn-danger"
              @click="handleRevoke(selectedInvitation.token_hash); backToCreate()"
            >Revoke</button>
          </template>
        </div>
      </div>

      <!-- Create form -->
      <div v-else-if="showCreate" class="flex flex-col h-full w-96">
        <div class="px-5 py-4 border-b border-gray-200 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">New invitation</h2>
          <p class="text-xs text-gray-400 mt-0.5">Create a link or send directly</p>
        </div>

        <div class="flex-1 overflow-y-auto px-5 py-4 space-y-4">
          <!-- Success — prominent, impossible to miss -->
          <div v-if="created" class="p-4 bg-emerald-50 border-2 border-emerald-300 rounded-lg">
            <div class="flex items-center gap-2 mb-2">
              <div class="i-carbon-checkmark-filled text-emerald-600 text-base" />
              <p class="text-sm font-semibold text-emerald-800">Invitation created</p>
            </div>
            <p class="text-xs text-emerald-700 mb-2">
              Share this link. It cannot be retrieved later.
            </p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-xs bg-white border border-emerald-200 rounded-md px-3 py-2 text-gray-700 select-all overflow-x-auto break-all">{{ created.url }}</code>
              <button
                class="btn-primary text-xs py-2 px-3 shrink-0"
                @click="copyUrl"
              >
                <div class="i-carbon-copy text-xs mr-1 inline-block align-middle" />
                Copy
              </button>
            </div>
            <p class="text-xs text-emerald-600 mt-2">Expires {{ formatDate(created.expires_at) }}</p>
          </div>

          <!-- Type -->
          <FormField label="Delivery">
            <div class="tab-group">
              <button
                v-for="t in [
                  { v: 'url', icon: 'i-carbon-link', label: 'Link' },
                  { v: 'email', icon: 'i-carbon-email', label: 'Email' },
                  { v: 'oauth', icon: 'i-carbon-locked', label: 'OAuth' },
                ]"
                :key="t.v"
                class="tab-btn tab-btn-sm flex items-center gap-1.5"
                :class="formType === t.v && 'tab-btn-active'"
                @click="formType = t.v as any"
              >
                <div :class="t.icon" class="text-xs" />
                {{ t.label }}
              </button>
            </div>
          </FormField>

          <!-- Identity -->
          <FormField
            v-if="formType !== 'url'"
            :label="formType === 'email' ? 'Email' : 'Provider:ID'"
            hint="Must match exactly on registration"
          >
            <input
              v-model="formIdentityValue"
              class="input-base"
              :placeholder="formType === 'email' ? 'user@example.com' : 'github:username'"
              :disabled="creating"
            />
          </FormField>

          <!-- Role -->
          <FormField label="Role">
            <select v-model="formRole" class="input-base" :disabled="creating">
              <option value="viewer">Viewer</option>
              <option value="author">Author</option>
              <option value="editor">Editor</option>
              <option value="moderator">Moderator</option>
              <option value="admin">Admin</option>
            </select>
          </FormField>

          <!-- Scope -->
          <FormField label="Access scope">
            <select v-model="formScopeType" class="input-base" :disabled="creating">
              <option value="site">Entire site</option>
              <option value="space">Space</option>
              <option value="category">Category</option>
              <option value="post">Post</option>
            </select>
          </FormField>

          <FormField v-if="formScopeType !== 'site'" label="Target">
            <input v-model="formScopeValue" class="input-base" placeholder="slug" :disabled="creating" />
          </FormField>

          <!-- Advanced -->
          <DisclosureSection v-model:open="showAdvanced" title="More options" size="sm" flush>
            <div class="space-y-3">
              <FormField label="Max uses">
                <select v-model.number="formMaxUses" class="input-base" :disabled="creating">
                  <option :value="1">Single use</option>
                  <option :value="5">5 uses</option>
                  <option :value="10">10 uses</option>
                  <option :value="25">25 uses</option>
                  <option :value="999999">Unlimited</option>
                </select>
              </FormField>
              <FormField label="Landing theme">
                <select v-model="formTheme" class="input-base" :disabled="creating">
                  <option value="">Default</option>
                  <option v-for="t in themes" :key="t.id" :value="t.id">{{ t.name }}</option>
                </select>
              </FormField>
              <FormField label="Message" hint="Shown on the landing page">
                <textarea
                  v-model="formMessage"
                  class="input-base"
                  rows="2"
                  placeholder="Welcome!"
                  :disabled="creating"
                  style="resize:vertical"
                />
              </FormField>
            </div>
          </DisclosureSection>
        </div>

        <div class="px-5 py-3 border-t border-gray-200 flex gap-2 justify-end shrink-0">
          <button class="btn-secondary" @click="resetForm">Reset</button>
          <button class="btn-primary" :disabled="creating" @click="handleCreate">
            {{ creating ? 'Creating…' : 'Create' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
