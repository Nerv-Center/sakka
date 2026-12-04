<script setup lang="ts">
import { computed, watch, ref, nextTick, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoleLabel } from '@/composables/useRoleLabel'
import type { InvitationEntry, SpaceInfo } from '@/api/types'
import { useInvitationCrud } from '@/composables/useInvitationCrud'
import { useInvitationsI18n } from '@/composables/useInvitationsI18n'
import { useUiDates } from '@/composables/useUiDates'
import { useInvitationForm } from '@/composables/useInvitationForm'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import IconButton from '@/components/ui/IconButton.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import TabBar from '@/components/ui/TabBar.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'

const props = withDefaults(defineProps<{ scope?: SpaceInfo | null }>(), { scope: null })
const scopeRef = computed(() => props.scope)
const { t } = useInvitationsI18n()

const {
  allInvitations, counts, themes, error, loading,
  selectedInvitation, activeTab,
  table, columns,
  selectInvitation: rawSelectInvitation, closeDetails,
  handleRevoke, handlePurge,
  isActive, statusVariant, statusLabel, scopeLabel,
} = useInvitationCrud(t, scopeRef)

// Create and edit keep their own errors, so neither shows up with the other.
const createError = ref('')
const editError = ref('')
const form = useInvitationForm({ allInvitations, counts, themes, selectedInvitation, createError, editError, scope: scopeRef, t })
const {
  formType, formIdentityValue, formRole, formScopeType,
  formScopeValue, formMaxUses, formTheme, formMessage, showAdvanced,
  creating, created, createdUrls, resetForm, handleCreate, copyUrl,
  editing, editForm, editSaving, startEdit, cancelEdit, saveEdit,
} = form

// Shared admin strings (common actions, role names) stay in the global messages.
const { t: tShared } = useI18n()
const { date: formatDate, dateTime, relative: formatRelative } = useUiDates()
const roleLabel = useRoleLabel()

const tabs = computed(() => [
  { id: 'all', label: t('status.all'), count: counts.value.active + counts.value.used + counts.value.expired },
  { id: 'active', label: t('status.active'), count: counts.value.active },
  { id: 'used', label: t('status.used'), count: counts.value.used },
  { id: 'expired', label: t('status.expired'), count: counts.value.expired },
])

const headerTitle = computed(() => props.scope ? t('titleInSpace', { name: props.scope.name }) : t('title'))
const headerCount = computed(() => t('counts', { ...counts.value }))

const roleOptions = computed(() => (props.scope ? ['reader', 'author', 'editor', 'space-admin'] : ['user', 'admin'])
  .map(value => ({ value, label: tShared(`roles.${value}`) })))
const scopeTypeOptions = computed(() => (['site', 'space', 'category', 'post'] as const)
  .map(value => ({ value, label: t(`scopeLabel.${value}`) })))
const maxUsesOptions = computed(() => [
  { value: '1', label: t('maxUses.single') },
  ...[5, 10, 25].map(n => ({ value: String(n), label: t('maxUses.count', { n }, n) })),
  { value: '999999', label: t('maxUses.unlimited') },
])
function themeOptions(noneLabel: string) {
  return [{ value: '', label: noneLabel }, ...themes.value.map(theme => ({ value: theme.id, label: theme.name }))]
}
const deliveryOptions = [
  { value: 'url', icon: 'i-carbon-link' },
  { value: 'email', icon: 'i-carbon-email' },
  { value: 'oauth', icon: 'i-carbon-locked' },
] as const

function deliveryLabel(type: string | null | undefined) {
  return type === 'email' ? t('delivery.email') : type === 'oauth' ? t('delivery.oauth') : t('delivery.url')
}
function typeIcon(type: string | null | undefined) {
  return type === 'email' ? 'i-carbon-email' : type === 'oauth' ? 'i-carbon-locked' : 'i-carbon-link'
}
function recipient(inv: InvitationEntry) {
  return inv.identity_value ?? inv.email ?? t('link')
}
/** The recipient as an accessible name: the email or identity, or "link invitation". */
function recipientName(inv: InvitationEntry) {
  return inv.identity_value ?? inv.email ?? t('linkInvitation')
}
function usesText(inv: InvitationEntry) {
  return inv.max_uses >= 999999
    ? t('usesUnlimited', { used: inv.use_count })
    : t('uses', { used: inv.use_count, max: inv.max_uses })
}
function expirySentence(inv: InvitationEntry) {
  return inv.expires_at * 1000 > Date.now()
    ? t('expiresRelative', { relative: formatRelative(inv.expires_at) })
    : t('expiredOn', { date: formatDate(inv.expires_at) })
}

const surface = ref<HTMLElement | null>(null)
const panelHeading = ref<HTMLElement | null>(null)
const compact = ref(false)
let resizeObserver: ResizeObserver | null = null
let detailsOpener: HTMLElement | null = null

// The shell/sidebar can leave little room even in a wide browser window.
// Measure the actual surface, and keep the open details on resize.
function updateLayout(width: number) {
  if (width > 0) compact.value = width < 1024
}

onMounted(() => {
  if (!surface.value) return
  updateLayout(surface.value.clientWidth)
  resizeObserver = new ResizeObserver(entries => {
    const entry = entries[0]
    if (entry) updateLayout(entry.contentRect.width)
  })
  resizeObserver.observe(surface.value)
})
onUnmounted(() => resizeObserver?.disconnect())

// In a space the default invite role is a per-space role, not a system role.
watch(scopeRef, (s) => {
  if (s) {
    formRole.value = 'author'
    if (editForm.value) editForm.value.role = editForm.value.role || 'author'
  }
}, { immediate: true })

const createOpen = ref(false)

function openCreate() {
  // A finished invitation is not a draft: the next one starts from a clean form.
  if (created.value) {
    resetForm()
    if (props.scope) formRole.value = 'author'
  }
  createError.value = ''
  createOpen.value = true
}

function closeCreate() {
  createOpen.value = false
}

async function selectInvitation(inv: InvitationEntry) {
  detailsOpener = document.activeElement instanceof HTMLElement ? document.activeElement : null
  rawSelectInvitation(inv)
  editing.value = false
  editError.value = ''
  await nextTick()
  if (compact.value) panelHeading.value?.focus()
}

async function closePanel() {
  closeDetails()
  editing.value = false
  await nextTick()
  if (detailsOpener?.isConnected) detailsOpener.focus()
  detailsOpener = null
}

// Revoke and Purge expired delete data, so both ask first.
const pendingRevoke = ref<InvitationEntry | null>(null)
const purgePending = ref(false)

const revokeQuestion = computed(() => {
  const inv = pendingRevoke.value
  if (!inv) return ''
  const name = inv.identity_value ?? inv.email
  return name ? t('revokeConfirm.message', { recipient: name }) : t('revokeConfirm.messageLink')
})

async function confirmRevoke() {
  const inv = pendingRevoke.value
  pendingRevoke.value = null
  if (inv) await handleRevoke(inv.token_hash)
}

async function confirmPurge() {
  purgePending.value = false
  await handlePurge()
}

function copyLink(url: string) {
  navigator.clipboard.writeText(url)
}
</script>

<template>
  <div ref="surface" data-testid="invitations-surface" class="flex flex-col h-full min-h-0 min-w-0">
    <!-- Wraps so the count and New invitation stay on screen on a phone. -->
    <PageHeader class="flex-wrap gap-y-2" :title="headerTitle" :count="headerCount">
      <template #actions>
        <button type="button" class="btn-primary flex items-center gap-1.5 shrink-0 whitespace-nowrap" @click="openCreate">
          <div class="i-carbon-add text-sm" aria-hidden="true" />
          {{ t('newInvitation') }}
        </button>
      </template>
    </PageHeader>

    <div class="flex flex-1 min-h-0 min-w-0">
      <!-- List -->
      <div v-show="!compact || !selectedInvitation" data-testid="invitations-list" class="flex-1 min-h-0 min-w-0 overflow-y-auto p-4">
        <ErrorBanner v-if="error" :message="error" class="mb-3" @dismiss="error = ''" />

        <DataTable
          :rows="table.rows.value"
          :layout="compact ? 'cards' : 'auto'"
          :key-fn="row => row.token_hash"
          :columns="columns"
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
            <div class="flex flex-wrap items-center gap-3">
              <TabBar v-model="activeTab" :tabs="tabs" :label="t('statusTabs')" />
              <div class="flex-1" />
              <div class="relative basis-44 grow sm:grow-0 sm:w-56 min-w-0">
                <div class="i-carbon-search absolute left-2 top-1/2 -translate-y-1/2 text-xs text-admin-muted" aria-hidden="true" />
                <input
                  v-model="table.search.value"
                  class="input-base pl-7 py-1 text-xs"
                  :aria-label="t('search')"
                  :placeholder="t('searchPlaceholder')"
                />
              </div>
              <!-- Purge deletes expired invitations across the whole instance, so a space does not offer it. -->
              <button
                v-if="!scope && counts.expired > 0"
                type="button"
                class="btn-secondary text-xs flex items-center gap-1.5 shrink-0"
                @click="purgePending = true"
              >
                <div class="i-carbon-trash-can text-xs" aria-hidden="true" />
                {{ t('purgeExpired') }}
              </button>
            </div>
          </template>

          <template #row="{ row }">
            <td class="px-4 py-2.5 cursor-pointer" @click="selectInvitation(row)">
              <div class="flex items-center gap-2 min-w-0">
                <div :class="[typeIcon(row.identity_type), isActive(row) ? 'text-admin-accent' : 'text-admin-muted']" class="text-sm shrink-0" aria-hidden="true" />
                <div class="min-w-0">
                  <button type="button" class="block max-w-full p-0 border-none bg-transparent text-left text-sm text-admin-fg truncate cursor-pointer" :aria-label="t('openFor', { recipient: recipientName(row) })">{{ recipient(row) }}</button>
                  <div class="text-[11px] text-admin-muted">{{ t('createdOn', { date: formatDate(row.created_at) }) }}</div>
                </div>
              </div>
            </td>
            <td class="px-4 py-2.5 cursor-pointer text-xs text-admin-fg" @click="selectInvitation(row)">{{ roleLabel(row.role) }}</td>
            <td class="px-4 py-2.5 cursor-pointer text-xs text-admin-fg" @click="selectInvitation(row)">{{ scopeLabel(row) }}</td>
            <td class="px-4 py-2.5 cursor-pointer" @click="selectInvitation(row)">
              <Badge :variant="statusVariant(row)" size="xs">{{ statusLabel(row) }}</Badge>
            </td>
            <td class="px-4 py-2.5 cursor-pointer text-xs text-admin-muted" @click="selectInvitation(row)">{{ usesText(row) }}</td>
            <td class="px-4 py-2.5 cursor-pointer text-xs text-admin-muted" :title="dateTime(row.expires_at)" @click="selectInvitation(row)">{{ formatDate(row.expires_at) }}</td>
            <td class="px-4 py-2.5 text-right">
              <button
                v-if="isActive(row)"
                type="button"
                class="btn-secondary text-xs"
                :aria-label="t('revokeFor', { recipient: recipientName(row) })"
                @click.stop="pendingRevoke = row"
              >{{ t('revoke') }}</button>
            </td>
          </template>

          <template #card="{ row }">
            <div class="flex items-start justify-between gap-2 mb-1.5">
              <div class="flex items-start gap-2 min-w-0">
                <div :class="[typeIcon(row.identity_type), isActive(row) ? 'text-admin-accent' : 'text-admin-muted']" class="text-sm shrink-0 mt-0.5" aria-hidden="true" />
                <span class="text-sm text-admin-fg min-w-0 break-all">{{ recipient(row) }}</span>
              </div>
              <Badge :variant="statusVariant(row)" size="xs">{{ statusLabel(row) }}</Badge>
            </div>
            <div class="data-card-field invitation-card-fields">
              <span class="data-card-label">{{ t('type') }}</span>
              <span class="data-card-value">{{ deliveryLabel(row.identity_type) }}</span>
              <span class="data-card-label">{{ t('columns.role') }}</span>
              <span class="data-card-value">{{ roleLabel(row.role) }}</span>
              <span class="data-card-label">{{ t('columns.scope') }}</span>
              <span class="data-card-value">{{ scopeLabel(row) }}</span>
              <span class="data-card-label">{{ t('columns.uses') }}</span>
              <span class="data-card-value">{{ usesText(row) }}</span>
              <span class="data-card-label">{{ t('columns.expires') }}</span>
              <span class="data-card-value" :title="dateTime(row.expires_at)">{{ formatDate(row.expires_at) }}</span>
            </div>
            <div class="flex flex-wrap gap-2 mt-2.5 pt-2 border-t border-admin-border">
              <button type="button" class="btn-secondary text-xs" @click.stop="selectInvitation(row)">{{ t('details') }}</button>
              <button
                v-if="isActive(row)"
                type="button"
                class="btn-secondary text-xs"
                :aria-label="t('revokeFor', { recipient: recipientName(row) })"
                @click.stop="pendingRevoke = row"
              >{{ t('revoke') }}</button>
            </div>
          </template>

          <template #empty>
            <LoadingPlaceholder v-if="loading" :text="tShared('common.loading')" />
            <div v-else class="flex flex-col items-center gap-2">
              <div class="i-carbon-email text-2xl text-admin-muted" aria-hidden="true" />
              <span class="text-sm text-admin-muted">{{ t(`empty.${activeTab}`) }}</span>
            </div>
          </template>
        </DataTable>
      </div>

      <!-- Details panel -->
      <aside
        v-if="selectedInvitation"
        data-testid="invitation-panel"
        class="bg-admin-surface flex flex-col min-h-0 min-w-0 shrink-0 overflow-hidden"
        :class="compact ? 'w-full' : 'w-96 border-l border-admin-border'"
      >
        <ErrorBanner v-if="compact && error" :message="error" class="mx-4 mt-3" @dismiss="error = ''" />
        <ErrorBanner v-if="editError" :message="editError" class="mx-4 mt-3" @dismiss="editError = ''" />
        <div class="px-5 py-4 border-b border-admin-border shrink-0 flex items-center gap-2">
          <IconButton icon="i-carbon-arrow-left" :label="t('back')" @click="closePanel" />
          <div class="min-w-0">
            <h2 ref="panelHeading" tabindex="-1" class="text-sm font-semibold text-admin-fg">{{ t('detailsTitle') }}</h2>
            <p class="text-xs text-admin-muted mt-0.5">{{ t('createdOn', { date: formatDate(selectedInvitation.created_at) }) }}</p>
          </div>
        </div>

        <div class="flex-1 min-h-0 min-w-0 overflow-y-auto px-5 py-4 space-y-4">
          <div class="flex items-center gap-2">
            <Badge :variant="statusVariant(selectedInvitation)" size="xs">{{ statusLabel(selectedInvitation) }}</Badge>
            <span class="text-xs text-admin-muted" :title="dateTime(selectedInvitation.expires_at)">{{ expirySentence(selectedInvitation) }}</span>
          </div>

          <!-- The raw link exists only in this browser session, for invitations created here. -->
          <FormField v-if="createdUrls.has(selectedInvitation.token_hash)" :label="t('inviteLink')">
            <div class="flex items-center gap-2">
              <code class="flex-1 min-w-0 text-xs bg-admin-surface border border-admin-border rounded-md px-2 py-1.5 text-admin-muted select-all break-all">{{ createdUrls.get(selectedInvitation.token_hash) }}</code>
              <IconButton icon="i-carbon-copy" :label="t('copyLink')" @click="copyLink(createdUrls.get(selectedInvitation.token_hash)!)" />
            </div>
          </FormField>
          <FormField v-else-if="!selectedInvitation.identity_type" :label="t('inviteLink')">
            <p class="text-xs text-admin-muted italic">{{ t('linkNotStored') }}</p>
          </FormField>

          <FormField :label="t('fields.recipient')">
            <div class="flex items-center gap-2">
              <div :class="typeIcon(selectedInvitation.identity_type)" class="text-sm text-admin-muted shrink-0" aria-hidden="true" />
              <div class="text-sm text-admin-fg min-w-0 break-all">
                {{ selectedInvitation.identity_value ?? selectedInvitation.email ?? t('anyoneWithLink') }}
              </div>
            </div>
          </FormField>

          <FormField :label="t('fields.role')">
            <OptionSelect
              v-if="editing"
              v-model="editForm.role"
              :options="roleOptions"
              :aria-label="t('fields.role')"
              :placeholder="t('fields.role')"
              :clearable="false"
              size="lg"
            />
            <span v-else class="text-sm text-admin-fg">{{ roleLabel(selectedInvitation.role) }}</span>
          </FormField>

          <FormField :label="t('fields.access')">
            <div v-if="editing" class="flex flex-wrap gap-2">
              <OptionSelect
                v-model="editForm.scope_type"
                :options="scopeTypeOptions"
                :aria-label="t('fields.access')"
                :placeholder="t('fields.access')"
                :clearable="false"
                size="lg"
              />
              <input
                v-if="editForm.scope_type !== 'site'"
                v-model="editForm.scope_value"
                class="input-base text-sm flex-1 min-w-0"
                :aria-label="t('fields.target')"
                :placeholder="t('placeholders.target')"
              />
            </div>
            <span v-else class="text-sm text-admin-fg break-all">{{ scopeLabel(selectedInvitation) }}</span>
          </FormField>

          <FormField :label="t('fields.maxUses')">
            <input v-if="editing" v-model.number="editForm.max_uses" type="number" min="1" class="input-base text-sm w-24" />
            <span v-else class="text-sm text-admin-fg">{{ usesText(selectedInvitation) }}</span>
          </FormField>

          <FormField :label="t('fields.theme')">
            <OptionSelect
              v-if="editing"
              v-model="editForm.theme"
              :options="themeOptions(t('none'))"
              :aria-label="t('fields.theme')"
              :placeholder="t('fields.theme')"
              :clearable="false"
              size="lg"
            />
            <span v-else-if="selectedInvitation.theme" class="text-sm text-admin-fg">{{ themes.find(th => th.id === selectedInvitation!.theme)?.name ?? selectedInvitation.theme }}</span>
            <span v-else class="text-sm text-admin-muted">{{ t('none') }}</span>
          </FormField>

          <FormField :label="t('fields.message')">
            <textarea v-if="editing" v-model="editForm.message" rows="3" class="input-base text-sm" :placeholder="t('placeholders.message')" />
            <p v-else-if="selectedInvitation.message" class="text-sm text-admin-fg">{{ selectedInvitation.message }}</p>
            <span v-else class="text-sm text-admin-muted">{{ t('none') }}</span>
          </FormField>

          <FormField :label="t('fields.tokenHash')">
            <code class="text-[10px] text-admin-muted font-mono select-all break-all">{{ selectedInvitation.token_hash }}</code>
          </FormField>

          <FormField v-if="(selectedInvitation.redeemers?.length ?? 0) > 0" :label="t('fields.redeemedBy')">
            <ul class="space-y-1">
              <li v-for="r in selectedInvitation.redeemers" :key="r.user_id" class="text-sm text-admin-fg flex items-center gap-2">
                <div class="i-carbon-user text-xs text-admin-muted" aria-hidden="true" />
                {{ r.username }}
                <span class="text-xs text-admin-muted">{{ formatDate(r.redeemed_at) }}</span>
              </li>
            </ul>
          </FormField>
        </div>

        <div class="px-5 py-3 border-t border-admin-border flex flex-wrap gap-2 justify-end shrink-0">
          <template v-if="editing">
            <button type="button" class="btn-secondary" @click="cancelEdit">{{ tShared('common.cancel') }}</button>
            <button type="button" class="btn-primary" :disabled="editSaving" @click="saveEdit">
              {{ editSaving ? t('saving') : tShared('common.save') }}
            </button>
          </template>
          <template v-else>
            <!-- Edit uses the instance invitation endpoint, which a space cannot call. -->
            <button v-if="!scope && isActive(selectedInvitation)" type="button" class="btn-secondary" @click="startEdit">{{ tShared('common.edit') }}</button>
            <button v-if="isActive(selectedInvitation)" type="button" class="btn-danger" @click="pendingRevoke = selectedInvitation">{{ t('revoke') }}</button>
          </template>
        </div>
      </aside>
    </div>

    <!-- New invitation -->
    <BaseModal v-if="createOpen" :title="t('newInvitation')" width="440px" :dismissible="!creating" @close="closeCreate">
      <div class="px-5 py-4 space-y-4">
        <ErrorBanner v-if="createError" :message="createError" @dismiss="createError = ''" />

        <div v-if="created" class="p-4 bg-emerald-50 border-2 border-emerald-300 rounded-lg">
          <div class="flex items-center gap-2 mb-2">
            <div class="i-carbon-checkmark-filled text-emerald-600 text-base" aria-hidden="true" />
            <p class="text-sm font-semibold text-emerald-800">{{ t('created.title') }}</p>
          </div>
          <p class="text-xs text-emerald-700 mb-2">{{ t('created.shareOnce') }}</p>
          <div class="flex flex-wrap items-center gap-2">
            <code class="flex-1 basis-48 min-w-0 text-xs bg-admin-surface border border-emerald-200 rounded-md px-3 py-2 text-admin-fg select-all overflow-x-auto break-all">{{ created.url }}</code>
            <button type="button" class="btn-primary text-xs py-2 px-3 shrink-0 ml-auto" @click="copyUrl">
              <div class="i-carbon-copy text-xs mr-1 inline-block align-middle" aria-hidden="true" />
              {{ t('created.copy') }}
            </button>
          </div>
          <p class="text-xs text-emerald-600 mt-2">{{ t('created.expires', { date: formatDate(created.expires_at) }) }}</p>
        </div>

        <FormField :label="t('fields.delivery')">
          <div class="tab-group flex-wrap">
            <button
              v-for="option in deliveryOptions"
              :key="option.value"
              type="button"
              class="tab-btn tab-btn-sm flex items-center gap-1.5"
              :class="formType === option.value && 'tab-btn-active'"
              :aria-pressed="formType === option.value"
              @click="formType = option.value"
            >
              <div :class="option.icon" class="text-xs" aria-hidden="true" />
              {{ deliveryLabel(option.value) }}
            </button>
          </div>
        </FormField>

        <FormField
          v-if="formType !== 'url'"
          :label="formType === 'email' ? t('fields.email') : t('fields.providerId')"
          :hint="t('fields.identityHint')"
        >
          <template #default="{ id, hintId }">
            <input
              :id="id"
              v-model="formIdentityValue"
              :aria-describedby="hintId"
              class="input-base"
              :placeholder="formType === 'email' ? t('placeholders.email') : t('placeholders.providerId')"
              :disabled="creating"
            />
          </template>
        </FormField>

        <FormField :label="t('fields.role')">
          <OptionSelect
            v-model="formRole"
            :options="roleOptions"
            :aria-label="t('fields.role')"
            :placeholder="t('fields.role')"
            :clearable="false"
            :disabled="creating"
            size="lg"
          />
        </FormField>

        <template v-if="!scope">
          <FormField :label="t('fields.access')">
            <OptionSelect
              v-model="formScopeType"
              :options="scopeTypeOptions"
              :aria-label="t('fields.access')"
              :placeholder="t('fields.access')"
              :clearable="false"
              :disabled="creating"
              size="lg"
            />
          </FormField>
          <FormField v-if="formScopeType !== 'site'" :label="t('fields.target')">
            <template #default="{ id }">
              <input :id="id" v-model="formScopeValue" class="input-base" :placeholder="t('placeholders.target')" :disabled="creating" />
            </template>
          </FormField>
        </template>
        <FormField v-else :label="t('fields.access')">
          <span class="text-sm text-admin-muted">{{ t('thisSpace', { name: scope.name }) }}</span>
        </FormField>

        <DisclosureSection v-model:open="showAdvanced" :title="t('moreOptions')" size="sm" flush>
          <div class="space-y-3">
            <FormField :label="t('fields.maxUses')">
              <OptionSelect
                :model-value="String(formMaxUses)"
                :options="maxUsesOptions"
                :aria-label="t('fields.maxUses')"
                :placeholder="t('fields.maxUses')"
                :clearable="false"
                :disabled="creating"
                size="lg"
                @update:model-value="value => formMaxUses = Number(value)"
              />
            </FormField>
            <FormField :label="t('fields.theme')">
              <OptionSelect
                v-model="formTheme"
                :options="themeOptions(t('defaultTheme'))"
                :aria-label="t('fields.theme')"
                :placeholder="t('fields.theme')"
                :clearable="false"
                :disabled="creating"
                size="lg"
              />
            </FormField>
            <FormField :label="t('fields.message')">
              <template #default="{ id }">
                <textarea
                  :id="id"
                  v-model="formMessage"
                  class="input-base"
                  rows="2"
                  :placeholder="t('placeholders.message')"
                  :disabled="creating"
                  style="resize:vertical"
                />
              </template>
            </FormField>
          </div>
        </DisclosureSection>
      </div>

      <template #footer>
        <button type="button" class="btn-secondary" :disabled="creating" @click="closeCreate">
          {{ created ? tShared('common.close') : tShared('common.cancel') }}
        </button>
        <button type="button" class="btn-primary" :disabled="creating" @click="handleCreate">
          {{ creating ? t('creating') : t('create') }}
        </button>
      </template>
    </BaseModal>

    <ConfirmModal
      v-if="pendingRevoke"
      :title="t('revokeConfirm.title')"
      :message="revokeQuestion"
      :confirm-label="t('revokeConfirm.confirm')"
      @confirm="confirmRevoke"
      @cancel="pendingRevoke = null"
    />
    <ConfirmModal
      v-if="purgePending"
      :title="t('purgeConfirm.title')"
      :message="t('purgeConfirm.message', { n: counts.expired }, counts.expired)"
      :confirm-label="t('purgeConfirm.confirm')"
      @confirm="confirmPurge"
      @cancel="purgePending = false"
    />
  </div>
</template>

<style scoped>
.invitation-card-fields { grid-template-columns: auto minmax(0, 1fr); }
.invitation-card-fields .data-card-value { overflow-wrap: anywhere; }
</style>
