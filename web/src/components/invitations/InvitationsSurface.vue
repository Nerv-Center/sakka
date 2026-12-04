<script setup lang="ts">
import { computed, watch, ref, nextTick, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoleLabel } from '@/composables/useRoleLabel'
import type { SpaceInfo } from '@/api/types'
import { useInvitationCrud } from '@/composables/useInvitationCrud'
import { useUiDates } from '@/composables/useUiDates'
import { useInvitationForm } from '@/composables/useInvitationForm'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import IconButton from '@/components/ui/IconButton.vue'

const props = withDefaults(defineProps<{ scope?: SpaceInfo | null }>(), { scope: null })
const scopeRef = computed(() => props.scope)

const {
  allInvitations, counts, themes, error, loading,
  showCreate, selectedInvitation, panelMode, activeTab,
  table,
  selectInvitation: rawSelectInvitation, backToCreate,
  handleRevoke, handlePurge,
  isActive, statusVariant, statusLabel,
} = useInvitationCrud(scopeRef)

const formError = ref('')
const form = useInvitationForm({ allInvitations, counts, themes, selectedInvitation, error: formError, scope: scopeRef })
const {
  formType, formIdentityValue, formRole, formScopeType,
  formScopeValue, formMaxUses, formTheme, formMessage, showAdvanced,
  creating, created, createdUrls, resetForm, handleCreate, copyUrl,
  editing, editForm, editSaving, startEdit, cancelEdit, saveEdit,
} = form

const { t } = useI18n()
const { date: formatDate, dateTime, relative: formatRelative } = useUiDates()
const roleLabel = useRoleLabel()
const tabs = computed(() => [
  { key: 'all' as const, label: 'All', count: undefined },
  { key: 'active' as const, label: 'Active', count: counts.value.active },
  { key: 'used' as const, label: 'Used', count: counts.value.used },
  { key: 'expired' as const, label: 'Expired', count: counts.value.expired },
])
const surface = ref<HTMLElement | null>(null)
const createTrigger = ref<HTMLButtonElement | null>(null)
const panelHeading = ref<HTMLElement | null>(null)
const compact = ref(false)
let resizeObserver: ResizeObserver | null = null

// The shell/sidebar can leave little room even in a wide browser window.
// Measure the actual surface, and keep the active editor intact on resize.
function updateLayout(width: number) {
  if (width > 0) compact.value = width < 1024
}

onMounted(() => {
  if (!surface.value) return
  updateLayout(surface.value.clientWidth)
  if (compact.value) showCreate.value = false
  resizeObserver = new ResizeObserver(entries => {
    const entry = entries[0]
    if (entry) updateLayout(entry.contentRect.width)
  })
  resizeObserver.observe(surface.value)
})
onUnmounted(() => resizeObserver?.disconnect())

async function focusPanel() {
  await nextTick()
  if (compact.value) panelHeading.value?.focus()
}

function _handleOpenCreate() {
  backToCreate()
  editing.value = false
  showCreate.value = true
  void focusPanel()
}

async function _handleClosePanel() {
  showCreate.value = false
  await nextTick()
  createTrigger.value?.focus()
}

// In a space the default invite role is a per-space role, not a system role.
watch(scopeRef, (s) => {
  if (s) {
    formRole.value = 'author'
    if (editForm.value) editForm.value.role = editForm.value.role || 'author'
  }
}, { immediate: true })

const headerTitle = computed(() => props.scope ? `Invitations — ${props.scope.name}` : 'Invitations')

function selectInvitation(inv: Parameters<typeof rawSelectInvitation>[0]) {
  rawSelectInvitation(inv, () => { editing.value = false })
  void focusPanel()
}

function copyLink(url: string) {
  navigator.clipboard.writeText(url)
}
</script>

<template>
  <div ref="surface" data-testid="invitations-surface" class="flex h-full min-h-0 min-w-0">
    <!-- Left: Invitation list -->
    <div v-show="!compact || !showCreate" data-testid="invitations-list" class="flex-1 flex flex-col min-h-0 min-w-0 border-r border-admin-border">
      <!-- Header -->
      <div class="px-4 py-4 border-b border-admin-border flex flex-wrap items-center gap-3 shrink-0 bg-admin-surface">
        <div class="flex-1 basis-48 min-w-0">
          <h1 class="text-lg font-semibold text-admin-fg break-words">{{ headerTitle }}</h1>
          <p class="text-xs text-admin-muted mt-1">
            {{ counts.active }} active, {{ counts.used }} used, {{ counts.expired }} expired
          </p>
        </div>
        <button
          ref="createTrigger"
          type="button"
          class="btn-primary flex items-center gap-1.5 shrink-0 whitespace-nowrap"
          @click="_handleOpenCreate"
        >
          <div class="i-carbon-add text-sm" aria-hidden="true" />
          New invitation
        </button>
      </div>

      <!-- Tabs + search -->
      <div class="flex flex-wrap items-center gap-3 px-4 py-2.5 border-b border-admin-border bg-admin-surface shrink-0">
        <div class="tab-group flex-wrap">
          <button
            v-for="tab in tabs"
            :key="tab.key"
            class="tab-btn"
            :class="activeTab === tab.key && 'tab-btn-active'"
            :aria-pressed="activeTab === tab.key"
            @click="activeTab = tab.key"
          >
            {{ tab.label }}
            <span v-if="tab.count != null" class="text-admin-muted ml-0.5">{{ tab.count }}</span>
          </button>
        </div>

        <!-- Search -->
        <div class="relative flex-1 basis-44 min-w-0">
          <div class="i-carbon-search absolute left-2 top-1/2 -translate-y-1/2 text-xs text-admin-muted" />
          <input
            v-model="table.search.value"
            class="input-base pl-7 py-1 text-xs"
            aria-label="Search invitations"
            placeholder="Search…"
          />
        </div>

        <!-- Purge: instance-wide operation — only shown at instance scope -->
        <button
          v-if="!scope && counts.expired > 0"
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
      <div class="flex-1 min-h-0 min-w-0 overflow-y-auto">
        <LoadingPlaceholder v-if="loading" text="Loading..." />

        <DataTable
          v-else
          :rows="table.rows.value"
          :layout="compact ? 'cards' : 'auto'"
          :key-fn="row => row.token_hash"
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
                  :class="isActive(row) ? 'bg-admin-accent-soft' : 'bg-admin-surface'"
                >
                  <div
                    :class="[
                      row.identity_type === 'email' ? 'i-carbon-email'
                        : row.identity_type === 'oauth' ? 'i-carbon-locked'
                        : 'i-carbon-link',
                      isActive(row) ? 'text-admin-accent' : 'text-admin-muted',
                    ]"
                    class="text-xs"
                  />
                </div>
                <div class="min-w-0">
                  <div class="text-sm text-admin-fg truncate">
                    {{ row.identity_value ?? row.email ?? row.token_hash.slice(0, 12) + '…' }}
                  </div>
                  <div class="text-[10px] text-admin-muted">
                    {{ row.identity_type ?? 'URL' }}, {{ formatDate(row.created_at) }}
                  </div>
                </div>
              </div>
            </td>
            <td class="px-4 py-2.5">
              <span class="text-xs text-admin-muted">{{ roleLabel(row.role) }}</span>
            </td>
            <td class="px-4 py-2.5">
              <span class="text-xs text-admin-muted">
                {{ row.scope_type }}{{ row.scope_value ? ': ' + row.scope_value : '' }}
              </span>
            </td>
            <td class="px-4 py-2.5">
              <Badge :variant="statusVariant(row)" size="xs">{{ statusLabel(row) }}</Badge>
            </td>
            <td class="px-4 py-2.5 text-xs text-admin-muted">
              {{ row.use_count }}/{{ row.max_uses >= 999999 ? '∞' : row.max_uses }}
            </td>
            <td class="px-4 py-2.5 text-xs text-admin-muted" :title="dateTime(row.expires_at)">
              {{ formatDate(row.expires_at) }}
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
            <div class="flex items-start justify-between gap-2 mb-1.5">
              <div class="flex items-start gap-2 min-w-0">
                <div
                  class="w-6 h-6 rounded flex items-center justify-center shrink-0"
                  :class="isActive(row) ? 'bg-admin-accent-soft' : 'bg-admin-surface'"
                >
                  <div
                    :class="[
                      row.identity_type === 'email' ? 'i-carbon-email'
                        : row.identity_type === 'oauth' ? 'i-carbon-locked'
                        : 'i-carbon-link',
                      isActive(row) ? 'text-admin-accent' : 'text-admin-muted',
                    ]"
                    class="text-xs"
                  />
                </div>
                <span class="text-sm text-admin-fg min-w-0 break-all">
                  {{ row.identity_value ?? row.email ?? row.token_hash.slice(0, 12) + '…' }}
                </span>
              </div>
              <Badge :variant="statusVariant(row)" size="xs">{{ statusLabel(row) }}</Badge>
            </div>
            <div class="data-card-field invitation-card-fields">
              <span class="data-card-label">Type</span>
              <span class="data-card-value">{{ row.identity_type ?? 'URL' }}</span>
              <span class="data-card-label">Role</span>
              <span class="data-card-value">{{ roleLabel(row.role) }}</span>
              <span class="data-card-label">Access</span>
              <span class="data-card-value">{{ row.scope_type }}{{ row.scope_value ? ': ' + row.scope_value : '' }}</span>
              <span class="data-card-label">Uses</span>
              <span class="data-card-value">{{ row.use_count }}/{{ row.max_uses >= 999999 ? '∞' : row.max_uses }}</span>
              <span class="data-card-label">Expires</span>
              <span class="data-card-value" :title="dateTime(row.expires_at)">{{ formatDate(row.expires_at) }}</span>
            </div>
            <div class="flex flex-wrap gap-2 mt-2.5 pt-2 border-t border-admin-border">
              <button
                class="px-2.5 py-1 text-xs rounded-md bg-admin-surface text-admin-muted border-none cursor-pointer hover:bg-admin-surface"
                @click.stop="selectInvitation(row)"
              >Details</button>
              <button
                v-if="isActive(row)"
                class="btn-danger text-xs px-2.5 py-1"
                @click.stop="handleRevoke(row.token_hash)"
              >Revoke</button>
            </div>
          </template>

          <template #empty>
            <div class="flex flex-col items-center gap-2">
              <div class="i-carbon-email text-2xl text-admin-muted" />
              <span class="text-sm text-admin-muted">
                {{ activeTab === 'all' ? 'No invitations yet.' : `No ${activeTab} invitations.` }}
              </span>
            </div>
          </template>
        </DataTable>
      </div>
    </div>

    <!-- Right: Panel (create or detail) -->
    <div
      v-show="showCreate"
      data-testid="invitation-panel"
      class="bg-admin-surface flex flex-col min-h-0 min-w-0 shrink-0 overflow-hidden"
      :class="compact ? 'w-full' : 'w-96'"
    >
      <ErrorBanner v-if="compact && error" :message="error" @dismiss="error = ''" class="mx-4 mt-3" />
      <ErrorBanner v-if="formError" :message="formError" @dismiss="formError = ''" class="mx-4 mt-3" />
      <!-- Detail view -->
      <div v-if="showCreate && panelMode === 'detail' && selectedInvitation" class="flex flex-col flex-1 min-h-0 min-w-0 w-full">
        <div class="px-5 py-4 border-b border-admin-border shrink-0 flex items-center gap-2">
          <button
            class="icon-btn w-6 h-6 text-xs"
            type="button"
            title="Back to invitations"
            aria-label="Back to invitations"
            @click="_handleClosePanel"
          >
            <div class="i-carbon-arrow-left text-sm" />
          </button>
          <div>
            <h2 ref="panelHeading" tabindex="-1" class="text-sm font-semibold text-admin-fg">Invitation details</h2>
            <p class="text-xs text-admin-muted mt-0.5">
              Created {{ formatDate(selectedInvitation.created_at) }}
            </p>
          </div>
        </div>

        <div class="flex-1 min-h-0 min-w-0 overflow-y-auto px-5 py-4 space-y-4">
          <!-- Status -->
          <div class="flex items-center gap-2">
            <Badge :variant="statusVariant(selectedInvitation)" size="xs">{{ statusLabel(selectedInvitation) }}</Badge>
            <span class="text-xs text-admin-muted">
              {{ isActive(selectedInvitation) ? formatRelative(selectedInvitation.expires_at) : 'Expired ' + formatDate(selectedInvitation.expires_at) }}
            </span>
          </div>

          <!-- Invite URL (only available for invitations created this session) -->
          <FormField v-if="createdUrls.has(selectedInvitation.token_hash)" label="Invite link">
            <div class="flex items-center gap-2">
              <code class="flex-1 min-w-0 text-xs bg-admin-surface border border-admin-border rounded-md px-2 py-1.5 text-admin-muted select-all break-all">{{ createdUrls.get(selectedInvitation.token_hash) }}</code>
              <button
                class="p-1.5 text-admin-muted hover:text-admin-accent transition-colors shrink-0"
                title="Copy link"
                @click="copyLink(createdUrls.get(selectedInvitation.token_hash)!)"
              >
                <div class="i-carbon-copy block text-sm" />
              </button>
            </div>
          </FormField>
          <FormField v-else-if="!selectedInvitation.identity_type" label="Invite link">
            <p class="text-xs text-admin-muted italic">Link was only shown at creation time</p>
          </FormField>

          <!-- Recipient -->
          <FormField label="Recipient">
            <div class="flex items-center gap-2">
              <div
                class="w-6 h-6 rounded flex items-center justify-center shrink-0"
                :class="isActive(selectedInvitation) ? 'bg-admin-accent-soft' : 'bg-admin-surface'"
              >
                <div
                  :class="[
                    selectedInvitation.identity_type === 'email' ? 'i-carbon-email'
                      : selectedInvitation.identity_type === 'oauth' ? 'i-carbon-locked'
                      : 'i-carbon-link',
                    isActive(selectedInvitation) ? 'text-admin-accent' : 'text-admin-muted',
                  ]"
                  class="text-xs"
                />
              </div>
              <div class="text-sm text-admin-fg min-w-0 break-all">
                {{ selectedInvitation.identity_value ?? selectedInvitation.email ?? 'URL-based (anonymous)' }}
              </div>
            </div>
          </FormField>

          <!-- Role -->
          <FormField label="Role">
            <template v-if="editing">
              <select v-model="editForm.role" class="input-base text-sm">
                <template v-if="scope">
                  <option value="reader">{{ t('roles.reader') }}</option>
                  <option value="author">{{ t('roles.author') }}</option>
                  <option value="editor">{{ t('roles.editor') }}</option>
                  <option value="space-admin">{{ t('roles.space-admin') }}</option>
                </template>
                <template v-else>
                  <option value="user">{{ t('roles.user') }}</option>
                  <option value="admin">{{ t('roles.admin') }}</option>
                </template>
              </select>
            </template>
            <span v-else class="text-sm text-admin-fg">{{ roleLabel(selectedInvitation.role) }}</span>
          </FormField>

          <!-- Scope -->
          <FormField label="Access">
            <template v-if="editing">
              <div class="flex gap-2">
                <select v-model="editForm.scope_type" class="input-base text-sm flex-1 min-w-0">
                  <option v-for="s in ['site', 'space', 'category', 'post']" :key="s" :value="s">{{ s }}</option>
                </select>
                <input v-if="editForm.scope_type !== 'site'" v-model="editForm.scope_value" class="input-base text-sm flex-1 min-w-0" placeholder="slug" />
              </div>
            </template>
            <span v-else class="text-sm text-admin-fg break-all">
              {{ selectedInvitation.scope_type }}{{ selectedInvitation.scope_value ? ': ' + selectedInvitation.scope_value : '' }}
            </span>
          </FormField>

          <!-- Uses -->
          <FormField label="Max uses">
            <template v-if="editing">
              <input v-model.number="editForm.max_uses" type="number" min="1" class="input-base text-sm w-24" />
            </template>
            <span v-else class="text-sm text-admin-fg">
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
            <span v-else-if="selectedInvitation.theme" class="text-sm text-admin-fg capitalize">{{ selectedInvitation.theme }}</span>
            <span v-else class="text-sm text-admin-muted">None</span>
          </FormField>

          <!-- Message -->
          <FormField label="Message">
            <template v-if="editing">
              <textarea v-model="editForm.message" rows="3" class="input-base text-sm" placeholder="Welcome message..." />
            </template>
            <p v-else-if="selectedInvitation.message" class="text-sm text-admin-fg italic">"{{ selectedInvitation.message }}"</p>
            <span v-else class="text-sm text-admin-muted">None</span>
          </FormField>

          <!-- Token hash (for reference) -->
          <FormField label="Token hash">
            <code class="text-[10px] text-admin-muted font-mono select-all break-all">{{ selectedInvitation.token_hash }}</code>
          </FormField>

          <!-- Redeemed by (oversight) -->
          <FormField v-if="(selectedInvitation.redeemers?.length ?? 0) > 0" label="Redeemed by">
            <ul class="space-y-1">
              <li
                v-for="r in selectedInvitation.redeemers"
                :key="r.user_id"
                class="text-sm text-admin-fg flex items-center gap-2"
              >
                <div class="i-carbon-user text-xs text-admin-muted" />
                {{ r.username }}
                <span class="text-xs text-admin-muted">{{ formatDate(r.redeemed_at) }}</span>
              </li>
            </ul>
          </FormField>
        </div>

        <!-- Actions -->
        <div class="px-5 py-3 border-t border-admin-border flex flex-wrap gap-2 justify-end shrink-0">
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
            <!-- Edit calls PUT /admin/invitations/* (instance-only) — hide in space scope -->
            <button
              v-if="!scope && isActive(selectedInvitation)"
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
      <div v-else-if="showCreate" class="flex flex-col flex-1 min-h-0 min-w-0 w-full">
        <div class="px-5 py-4 border-b border-admin-border shrink-0 flex items-start gap-2">
          <IconButton icon="i-carbon-arrow-left" label="Back to invitations" @click="_handleClosePanel" />
          <div class="min-w-0">
            <h2 ref="panelHeading" tabindex="-1" class="text-sm font-semibold text-admin-fg">New invitation</h2>
          </div>
        </div>

        <div class="flex-1 min-h-0 min-w-0 overflow-y-auto px-5 py-4 space-y-4">
          <!-- Success — prominent, impossible to miss -->
          <div v-if="created" class="p-4 bg-emerald-50 border-2 border-emerald-300 rounded-lg">
            <div class="flex items-center gap-2 mb-2">
              <div class="i-carbon-checkmark-filled text-emerald-600 text-base" />
              <p class="text-sm font-semibold text-emerald-800">Invitation created</p>
            </div>
            <p class="text-xs text-emerald-700 mb-2">
              Share this link. It cannot be retrieved later.
            </p>
            <div class="flex flex-wrap items-center gap-2">
              <code class="flex-1 basis-48 min-w-0 text-xs bg-admin-surface border border-emerald-200 rounded-md px-3 py-2 text-admin-fg select-all overflow-x-auto break-all">{{ created.url }}</code>
              <button
                class="btn-primary text-xs py-2 px-3 shrink-0 ml-auto"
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
            <div class="tab-group flex-wrap">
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

          <!-- Role — per-space roles in a space, system roles at instance -->
          <FormField label="Role">
            <select v-model="formRole" class="input-base" :disabled="creating">
              <template v-if="scope">
                <option value="reader">{{ t('roles.reader') }}</option>
                <option value="author">{{ t('roles.author') }}</option>
                <option value="editor">{{ t('roles.editor') }}</option>
                <option value="space-admin">{{ t('roles.space-admin') }}</option>
              </template>
              <template v-else>
                <option value="user">{{ t('roles.user') }}</option>
                <option value="admin">{{ t('roles.admin') }}</option>
              </template>
            </select>
          </FormField>

          <!-- Scope (instance only — in a space it is fixed to this space) -->
          <template v-if="!scope">
            <FormField label="Access">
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
          </template>
          <FormField v-else label="Access">
            <span class="text-sm text-admin-muted">This space ({{ scope.slug }})</span>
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
              <FormField label="Message">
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

        <div class="px-5 py-3 border-t border-admin-border flex flex-wrap gap-2 justify-end shrink-0">
          <button class="btn-secondary" @click="resetForm">Reset</button>
          <button class="btn-primary" :disabled="creating" @click="handleCreate">
            {{ creating ? 'Creating…' : 'Create' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.invitation-card-fields { grid-template-columns: auto minmax(0, 1fr); }
.invitation-card-fields .data-card-value { overflow-wrap: anywhere; }
</style>
