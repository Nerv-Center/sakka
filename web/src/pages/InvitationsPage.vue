<script setup lang="ts">
import { ref, computed } from 'vue'
import { toErrorMessage } from '@/utils/error'
import { listInvitations, createInvitation, revokeInvitation, purgeExpiredInvitations, listInvitationThemes } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import type { InvitationEntry, StatusCounts, CreateInvitationResponse, CreateInvitationPayload, ThemeInfo } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import Badge from '@/components/ui/Badge.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

const invitations = ref<InvitationEntry[]>([])
const counts = ref<StatusCounts>({ active: 0, used: 0, expired: 0 })
const themes = ref<ThemeInfo[]>([])
const error = ref('')

const showCreate = ref(true)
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
          class="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm border transition-colors"
          :class="showCreate ? 'border-gray-300 text-gray-500 hover:text-gray-700' : 'border-indigo-400 bg-indigo-500 text-white'"
          @click="showCreate = !showCreate; if (!showCreate) resetForm()"
        >
          <div :class="showCreate ? 'i-carbon-close' : 'i-carbon-add'" class="text-sm" />
          {{ showCreate ? 'Close' : 'New' }}
        </button>
      </div>

      <!-- Tabs -->
      <div class="flex border-b border-gray-200 bg-white shrink-0">
        <button
          v-for="tab in [
            { key: 'all', label: 'All' },
            { key: 'active', label: 'Active', count: counts.active },
            { key: 'used', label: 'Used', count: counts.used },
            { key: 'expired', label: 'Expired', count: counts.expired },
          ]"
          :key="tab.key"
          class="px-4 py-2.5 text-xs border-b-2 transition-colors"
          :class="activeTab === tab.key
            ? 'text-indigo-600 border-indigo-500 font-medium'
            : 'text-gray-400 border-transparent hover:text-gray-600'"
          @click="activeTab = tab.key as any"
        >
          {{ tab.label }}
          <span v-if="tab.count != null" class="text-gray-300 ml-0.5">({{ tab.count }})</span>
        </button>
        <div class="flex-1" />
        <button
          v-if="counts.expired > 0"
          class="text-xs text-gray-400 hover:text-red-500 px-4 flex items-center gap-1"
          @click="handlePurge"
        >
          <div class="i-carbon-trash-can text-xs" />
          Purge
        </button>
      </div>

      <!-- Error -->
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" class="mx-4 mt-3" />

      <!-- List -->
      <div class="flex-1 overflow-y-auto">
        <LoadingPlaceholder v-if="loading" text="Loading..." />

        <template v-else-if="filteredInvitations.length > 0">
          <div
            v-for="inv in filteredInvitations"
            :key="inv.token_hash"
            class="px-6 py-3 border-b border-gray-100 flex items-center gap-3 hover:bg-gray-50 transition-colors"
          >
            <!-- Icon -->
            <div
              class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0"
              :class="isActive(inv) ? 'bg-indigo-50' : 'bg-gray-100'"
            >
              <div
                :class="[
                  inv.identity_type === 'email' ? 'i-carbon-email'
                    : inv.identity_type === 'oauth' ? 'i-carbon-locked'
                    : 'i-carbon-link',
                  isActive(inv) ? 'text-indigo-500' : 'text-gray-400',
                ]"
                class="text-sm"
              />
            </div>

            <!-- Info -->
            <div class="flex-1 min-w-0">
              <div class="text-sm font-medium text-gray-800 truncate">
                {{ inv.identity_value ?? inv.email ?? inv.token_hash.slice(0, 12) + '…' }}
              </div>
              <div class="text-xs text-gray-400 mt-0.5">
                {{ inv.role }} · {{ inv.scope_type }}{{ inv.scope_value ? ': ' + inv.scope_value : '' }}
                · {{ inv.use_count }}/{{ inv.max_uses >= 999999 ? '∞' : inv.max_uses }} uses
                <template v-if="isActive(inv)"> · {{ formatRelative(inv.expires_at) }} left</template>
              </div>
            </div>

            <!-- Status -->
            <Badge :variant="statusVariant(inv)" size="xs">{{ statusLabel(inv) }}</Badge>

            <!-- Revoke -->
            <button
              v-if="isActive(inv)"
              class="text-xs text-gray-400 hover:text-red-500 transition-colors shrink-0"
              @click="handleRevoke(inv.token_hash)"
            >Revoke</button>
          </div>
        </template>

        <div v-else class="flex flex-col items-center justify-center py-16 text-gray-400">
          <div class="i-carbon-email text-3xl text-gray-300 mb-2" />
          <span class="text-sm">{{ activeTab === 'all' ? 'No invitations yet.' : `No ${activeTab} invitations.` }}</span>
        </div>
      </div>
    </div>

    <!-- Right: Create panel (collapsible) -->
    <div
      class="bg-white flex flex-col shrink-0 transition-all duration-250 overflow-hidden"
      :class="showCreate ? 'w-96' : 'w-0'"
    >
      <div v-if="showCreate" class="flex flex-col h-full w-96">
        <!-- Panel header -->
        <div class="px-5 py-4 border-b border-gray-200 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">New invitation</h2>
          <p class="text-xs text-gray-400 mt-0.5">Create a link or send to someone directly</p>
        </div>

        <!-- Panel body (scrollable) -->
        <div class="flex-1 overflow-y-auto px-5 py-4 space-y-4">
          <!-- Success banner -->
          <div v-if="created" class="p-3 bg-emerald-50 border border-emerald-200 rounded-md">
            <p class="text-xs font-medium text-emerald-800 mb-1">Invitation created</p>
            <div class="flex items-center gap-1.5">
              <code class="flex-1 text-[10px] bg-white border border-emerald-200 rounded px-1.5 py-1 text-gray-600 select-all overflow-x-auto">{{ created.url }}</code>
              <button class="btn-secondary text-[10px] py-1 px-2" @click="copyUrl">Copy</button>
            </div>
            <p class="text-[10px] text-emerald-600 mt-1">Expires {{ formatDate(created.expires_at) }}</p>
          </div>

          <!-- Type -->
          <FormField label="Delivery">
            <div class="flex gap-1">
              <button
                v-for="t in [
                  { v: 'url', icon: 'i-carbon-link', label: 'Link' },
                  { v: 'email', icon: 'i-carbon-email', label: 'Email' },
                  { v: 'oauth', icon: 'i-carbon-locked', label: 'OAuth' },
                ]"
                :key="t.v"
                class="flex-1 flex items-center justify-center gap-1 py-1.5 rounded text-xs border transition-colors"
                :class="formType === t.v
                  ? 'bg-indigo-500 text-white border-indigo-500'
                  : 'border-gray-200 text-gray-500 hover:border-gray-300'"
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

        <!-- Panel footer -->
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
