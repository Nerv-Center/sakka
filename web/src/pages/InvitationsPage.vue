<script setup lang="ts">
import { ref, computed } from 'vue'
import { toErrorMessage } from '@/utils/error'
import { listInvitations, createInvitation, revokeInvitation, purgeExpiredInvitations, listInvitationThemes } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import type { InvitationEntry, StatusCounts, CreateInvitationResponse, CreateInvitationPayload, ThemeInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import ItemRow from '@/components/ui/ItemRow.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

const invitations = ref<InvitationEntry[]>([])
const counts = ref<StatusCounts>({ active: 0, used: 0, expired: 0 })
const themes = ref<ThemeInfo[]>([])
const error = ref('')

const showCreate = ref(false)
const creating = ref(false)
const created = ref<CreateInvitationResponse & { url: string } | null>(null)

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
  invitations.value = invResp.invitations
  counts.value = invResp.counts
  themes.value = themeList
}, error)

const filteredInvitations = computed(() => {
  const now = Date.now() / 1000
  return invitations.value.filter(inv => {
    if (activeTab.value === 'active') return inv.use_count < inv.max_uses && inv.expires_at > now
    if (activeTab.value === 'used') return inv.use_count >= inv.max_uses
    if (activeTab.value === 'expired') return inv.expires_at <= now && inv.use_count < inv.max_uses
    return true
  })
})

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

    const listResp = await listInvitations()
    invitations.value = listResp.invitations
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
    invitations.value = invitations.value.filter(i => i.token_hash !== tokenHash)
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
    invitations.value = resp.invitations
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

function formatDate(ts: number) {
  return new Date(ts * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })
}

function formatRelative(ts: number) {
  const diff = ts * 1000 - Date.now()
  if (diff < 0) return 'expired'
  const days = Math.floor(diff / 86400000)
  const hours = Math.floor((diff % 86400000) / 3600000)
  if (days > 0) return `${days}d ${hours}h`
  return `${hours}h`
}
</script>

<template>
  <PageHeader title="Invitations" :count="`${counts.active} active`">
    <template #actions>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showCreate = !showCreate; if (!showCreate) resetForm()"
      >
        <div class="i-carbon-add text-base" />
        {{ showCreate ? 'Cancel' : 'New invitation' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-4 sm:p-8">
    <div class="max-w-3xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <LoadingPlaceholder v-if="loading" text="Loading invitations..." />

      <template v-else>
        <!-- Create form -->
        <SectionCard v-if="showCreate" title="New invitation" class="mb-5">
          <!-- Success -->
          <div v-if="created" class="mb-4 p-3 bg-emerald-50 border border-emerald-200 rounded-md">
            <p class="text-sm font-medium text-emerald-800 mb-1">Invitation created</p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-xs bg-white border border-emerald-200 rounded px-2 py-1.5 text-gray-700 select-all overflow-x-auto">{{ created.url }}</code>
              <button class="btn-secondary text-xs" @click="navigator.clipboard.writeText(created!.url)">Copy</button>
            </div>
            <p class="text-xs text-emerald-600 mt-1">Expires {{ formatDate(created.expires_at) }}</p>
          </div>

          <!-- Type -->
          <FormField label="Type" class="mb-3">
            <div class="flex gap-1.5">
              <button
                v-for="t in [
                  { v: 'url', icon: 'i-carbon-link', label: 'URL link' },
                  { v: 'email', icon: 'i-carbon-email', label: 'Email' },
                  { v: 'oauth', icon: 'i-carbon-locked', label: 'OAuth / eIDAS' },
                ]"
                :key="t.v"
                class="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm transition-colors"
                :class="formType === t.v
                  ? 'bg-indigo-500 text-white'
                  : 'bg-white border border-gray-200 text-gray-600 hover:border-gray-300'"
                @click="formType = t.v as any"
              >
                <div :class="t.icon" class="text-sm" />
                {{ t.label }}
              </button>
            </div>
          </FormField>

          <!-- Identity -->
          <FormField
            v-if="formType !== 'url'"
            :label="formType === 'email' ? 'Email address' : 'Provider:ID'"
            :hint="'Must match exactly on registration'"
            class="mb-3"
          >
            <input
              v-model="formIdentityValue"
              class="input-base"
              :placeholder="formType === 'email' ? 'user@example.com' : 'github:username'"
              :disabled="creating"
            />
          </FormField>

          <!-- Role + Scope -->
          <div class="flex items-start gap-3 mb-3">
            <FormField label="Role" class="flex-1">
              <select v-model="formRole" class="input-base" :disabled="creating">
                <option value="viewer">Viewer</option>
                <option value="author">Author</option>
                <option value="editor">Editor</option>
                <option value="moderator">Moderator</option>
                <option value="admin">Admin</option>
              </select>
            </FormField>
            <FormField label="Scope" class="flex-1">
              <select v-model="formScopeType" class="input-base" :disabled="creating">
                <option value="site">Entire site</option>
                <option value="space">Space</option>
                <option value="category">Category</option>
                <option value="post">Post</option>
              </select>
            </FormField>
            <FormField v-if="formScopeType !== 'site'" label="Target" class="flex-1">
              <input v-model="formScopeValue" class="input-base" placeholder="slug" :disabled="creating" />
            </FormField>
          </div>

          <!-- Advanced -->
          <DisclosureSection
            v-model:open="showAdvanced"
            title="More options"
            size="sm"
            flush
            class="mb-3"
          >
            <div class="flex items-start gap-3 mb-3">
              <FormField label="Max uses" class="w-36">
                <select v-model.number="formMaxUses" class="input-base" :disabled="creating">
                  <option :value="1">Single use</option>
                  <option :value="5">5 uses</option>
                  <option :value="10">10 uses</option>
                  <option :value="25">25 uses</option>
                  <option :value="999999">Unlimited</option>
                </select>
              </FormField>
              <FormField label="Landing theme" class="w-44">
                <select v-model="formTheme" class="input-base" :disabled="creating">
                  <option value="">Default</option>
                  <option v-for="t in themes" :key="t.id" :value="t.id">{{ t.name }}</option>
                </select>
              </FormField>
            </div>
            <FormField label="Personal message" hint="Shown on the invitation landing page">
              <textarea v-model="formMessage" class="input-base" rows="2" placeholder="Welcome!" :disabled="creating" style="resize:vertical" />
            </FormField>
          </DisclosureSection>

          <!-- Actions -->
          <div class="flex gap-2 justify-end">
            <button class="btn-secondary" @click="showCreate = false; resetForm()">Cancel</button>
            <button class="btn-primary" :disabled="creating" @click="handleCreate">
              {{ creating ? 'Creating…' : 'Create' }}
            </button>
          </div>
        </SectionCard>

        <!-- Tabs -->
        <div class="flex items-center border-b border-gray-200 mb-4">
          <button
            v-for="tab in [
              { key: 'all', label: 'All' },
              { key: 'active', label: 'Active', count: counts.active },
              { key: 'used', label: 'Used', count: counts.used },
              { key: 'expired', label: 'Expired', count: counts.expired },
            ]"
            :key="tab.key"
            class="px-3 py-2 text-sm border-b-2 transition-colors"
            :class="activeTab === tab.key
              ? 'text-indigo-600 border-indigo-500 font-medium'
              : 'text-gray-400 border-transparent hover:text-gray-600'"
            @click="activeTab = tab.key as any"
          >
            {{ tab.label }}
            <span v-if="tab.count != null" class="text-gray-300 ml-0.5">{{ tab.count }}</span>
          </button>
          <div class="flex-1" />
          <button
            v-if="counts.expired > 0"
            class="text-xs text-gray-400 hover:text-red-500 flex items-center gap-1"
            @click="handlePurge"
          >
            <div class="i-carbon-trash-can text-sm" />
            Purge expired
          </button>
        </div>

        <!-- List -->
        <SectionCard v-if="filteredInvitations.length > 0" divided>
          <ItemRow v-for="inv in filteredInvitations" :key="inv.token_hash">
            <!-- Recipient -->
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-1.5">
                <div
                  :class="inv.identity_type
                    ? (inv.identity_type === 'email' ? 'i-carbon-email' : 'i-carbon-locked')
                    : 'i-carbon-link'"
                  class="text-gray-400 shrink-0"
                />
                <span class="text-sm font-medium text-gray-900 truncate">
                  {{ inv.identity_value ?? inv.email ?? inv.token_hash.slice(0, 12) + '…' }}
                </span>
              </div>
              <p class="text-xs text-gray-400 mt-0.5">
                {{ inv.identity_type ?? 'URL link' }}
                · {{ formatDate(inv.created_at) }}
                · {{ inv.use_count }}/{{ inv.max_uses >= 999999 ? '∞' : inv.max_uses }} uses
              </p>
            </div>

            <!-- Role -->
            <Badge :variant="inv.role === 'admin' ? 'indigo' : inv.role === 'moderator' ? 'scheduled' : 'gray'" size="xs">
              {{ inv.role }}
            </Badge>

            <!-- Scope -->
            <span v-if="inv.scope_type !== 'site'" class="text-xs text-gray-400">
              {{ inv.scope_type }}{{ inv.scope_value ? ': ' + inv.scope_value : '' }}
            </span>

            <!-- Status -->
            <Badge :variant="statusVariant(inv)" size="xs">{{ statusLabel(inv) }}</Badge>

            <!-- Expiry -->
            <span class="text-xs text-gray-400 w-16 text-right">
              {{ isActive(inv) ? formatRelative(inv.expires_at) : '' }}
            </span>

            <!-- Revoke -->
            <button
              v-if="isActive(inv)"
              class="btn-danger text-xs shrink-0"
              @click="handleRevoke(inv.token_hash)"
            >Revoke</button>
          </ItemRow>
        </SectionCard>

        <EmptyState v-else icon="i-carbon-email" compact>
          {{ activeTab === 'all' ? 'No invitations yet.' : `No ${activeTab} invitations.` }}
        </EmptyState>
      </template>
    </div>
  </div>
</template>
