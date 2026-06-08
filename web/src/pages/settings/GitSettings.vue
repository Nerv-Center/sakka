<script setup lang="ts">
import { ref, computed, onBeforeUnmount } from 'vue'
import {
  getGitStatus, getGitConfig, updateGitConfig, syncToRemote,
  listGitRemotes, createGitRemote, updateGitRemote, deleteGitRemote,
  syncGitRemote, getGitRemoteStatuses,
} from '@/api/client'
import type { GitStatus, GitConfigResponse, GitRemoteInfo, GitRemoteStatus } from '@/api/types'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { toErrorMessage } from '@/utils/error'

const status = ref<GitStatus | null>(null)
const config = ref<GitConfigResponse | null>(null)

const enabled = ref(false)
const remoteUrl = ref('')
const authMethod = ref('none')
const username = ref('')
const token = ref('')

const error = ref('')
const { isDirty: formDirty, takeSnapshot } = useFormSnapshot(() => [
  enabled.value, remoteUrl.value, authMethod.value, username.value,
])
const isDirty = computed(() => formDirty.value || token.value !== '')

// --- Content Remotes (codenames) ---
const remotes = ref<GitRemoteInfo[]>([])
const remoteStatuses = ref<GitRemoteStatus[]>([])

const showNewForm = ref(false)
const newCodename = ref('')
const newRemoteUrl = ref('')
const newAuthMethod = ref('none')
const newUsername = ref('')
const newToken = ref('')
const creating = ref(false)

const editingCodename = ref<string | null>(null)
const editUrl = ref('')
const editAuthMethod = ref('none')
const editUsername = ref('')
const editToken = ref('')

const syncingCodename = ref<string | null>(null)
const remoteSyncMessage = ref('')

function getRemoteStatus(codename: string): GitRemoteStatus | undefined {
  return remoteStatuses.value.find(s => s.codename === codename)
}

async function handleCreateRemote() {
  creating.value = true
  try {
    const remote = await createGitRemote({
      codename: newCodename.value,
      remote_url: newRemoteUrl.value,
      auth_method: newAuthMethod.value === 'none' ? undefined : newAuthMethod.value,
      username: newUsername.value || undefined,
      token: newToken.value || undefined,
    })
    remotes.value.push(remote)
    newCodename.value = ''
    newRemoteUrl.value = ''
    newAuthMethod.value = 'none'
    newUsername.value = ''
    newToken.value = ''
    showNewForm.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to create remote')
  } finally {
    creating.value = false
  }
}

function startEditRemote(remote: GitRemoteInfo) {
  editingCodename.value = remote.codename
  editUrl.value = remote.remote_url
  editAuthMethod.value = remote.auth_method
  editUsername.value = remote.username
  editToken.value = ''
}

async function saveEditRemote() {
  if (!editingCodename.value) return
  try {
    const updated = await updateGitRemote(editingCodename.value, {
      remote_url: editUrl.value,
      auth_method: editAuthMethod.value,
      username: editUsername.value,
      token: editToken.value || undefined,
    })
    const idx = remotes.value.findIndex(r => r.codename === editingCodename.value)
    if (idx !== -1) remotes.value[idx] = updated
    editingCodename.value = null
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update remote')
  }
}

async function handleDeleteRemote(codename: string, assignedSpaces: number) {
  const msg = assignedSpaces > 0
    ? `Delete "${codename}"? ${assignedSpaces} space(s) will become local-only.`
    : `Delete "${codename}"?`
  if (!confirm(msg)) return

  try {
    await deleteGitRemote(codename)
    remotes.value = remotes.value.filter(r => r.codename !== codename)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete remote')
  }
}

async function handleSyncRemote(codename: string) {
  syncingCodename.value = codename
  remoteSyncMessage.value = ''
  try {
    const result = await syncGitRemote(codename)
    remoteSyncMessage.value = result.message
    remoteStatuses.value = await getGitRemoteStatuses()
  } catch (e: unknown) {
    remoteSyncMessage.value = toErrorMessage(e, 'Sync failed')
  } finally {
    syncingCodename.value = null
  }
}

async function loadConfig() {
  const [s, c, r, rs] = await Promise.all([
    getGitStatus(), getGitConfig(), listGitRemotes(), getGitRemoteStatuses(),
  ])
  status.value = s
  config.value = c
  remotes.value = r
  remoteStatuses.value = rs
  enabled.value = c.enabled
  remoteUrl.value = c.remote_url ?? ''
  authMethod.value = c.auth_method ?? 'none'
  username.value = c.username ?? ''
  token.value = ''
  takeSnapshot()
}

useSettingsSave(isDirty, saveConfig, loadConfig)
const syncing = ref(false)
const syncMessage = ref('')
const syncError = ref('')

const authOptions = [
  { name: 'None', slug: 'none' },
  { name: 'Personal Access Token', slug: 'token' },
]

const { loading } = usePageLoad(loadConfig, error)

async function saveConfig() {
  config.value = await updateGitConfig({
    enabled: enabled.value,
    remote_url: remoteUrl.value || undefined,
    auth_method: authMethod.value,
    username: username.value || undefined,
    token: token.value || undefined,
  })
  token.value = ''
  status.value = await getGitStatus()
  takeSnapshot()
}

let syncTimer: ReturnType<typeof setTimeout> | null = null

async function handleSync() {
  syncing.value = true
  syncMessage.value = ''
  syncError.value = ''
  if (syncTimer) clearTimeout(syncTimer)
  try {
    const result = await syncToRemote()
    syncMessage.value = result.message
    status.value = await getGitStatus()
    syncTimer = setTimeout(() => { syncMessage.value = '' }, 5000)
  } catch (e: unknown) {
    syncError.value = toErrorMessage(e, 'Sync failed')
  } finally {
    syncing.value = false
  }
}

onBeforeUnmount(() => { if (syncTimer) clearTimeout(syncTimer) })
</script>

<template>
  <LoadingPlaceholder v-if="loading" text="Loading version settings..." />

  <template v-else>
    <div class="max-w-xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Version History -->
      <SectionCard title="Version History">
        <div class="space-y-3.5">
          <label class="flex items-center gap-3 cursor-pointer">
            <input
              v-model="enabled"
              type="checkbox"
              class="w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
            >
            <div>
              <span class="text-sm text-admin-fg">Automatically save versions when content changes</span>
              <p class="text-xs text-admin-muted mt-0.5">Every time you create, edit, or delete content, a version snapshot is saved</p>
            </div>
          </label>

          <div v-if="status" class="text-xs text-admin-muted flex items-center gap-1.5">
            <span v-if="status.initialized" class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-admin-muted"></span>
            <span v-if="status.initialized">{{ status.total_versions }} version{{ status.total_versions === 1 ? '' : 's' }} saved</span>
            <span v-else>Not initialized</span>
          </div>
        </div>
      </SectionCard>

      <!-- Content Remotes -->
      <SectionCard title="Content Remotes" description="Named git repos for pushing content. Assign spaces to remotes in the space editor.">
        <div v-if="remotes.length" class="space-y-3">
          <div v-for="remote in remotes" :key="remote.codename" class="border border-admin-border rounded-lg p-4">
            <template v-if="editingCodename === remote.codename">
              <div class="space-y-3">
                <div class="font-medium text-sm">{{ remote.codename }}</div>
                <FormField label="Remote URL">
                  <input v-model="editUrl" type="text" class="input-base font-mono">
                </FormField>
                <FormField label="Authentication">
                  <SearchSelect v-model="editAuthMethod" :options="authOptions" />
                </FormField>
                <template v-if="editAuthMethod === 'token'">
                  <FormField label="Username">
                    <input v-model="editUsername" type="text" class="input-base">
                  </FormField>
                  <FormField label="Token" :hint="remote.has_token ? 'Leave blank to keep existing token' : undefined">
                    <input v-model="editToken" type="password" class="input-base font-mono">
                  </FormField>
                </template>
                <div class="flex gap-2">
                  <button class="btn-primary btn-sm" @click="saveEditRemote">Save</button>
                  <button class="btn-secondary btn-sm" @click="editingCodename = null">Cancel</button>
                </div>
              </div>
            </template>
            <template v-else>
              <div class="flex items-center justify-between gap-4">
                <div class="min-w-0">
                  <div class="font-medium text-sm">{{ remote.codename }}</div>
                  <div class="text-xs text-admin-muted font-mono truncate">{{ remote.remote_url }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">
                    {{ remote.assigned_spaces }} space{{ remote.assigned_spaces === 1 ? '' : 's' }}
                    <template v-if="getRemoteStatus(remote.codename)?.unpushed_count">
                      &middot; {{ getRemoteStatus(remote.codename)!.unpushed_count }} unpushed
                    </template>
                  </div>
                </div>
                <div class="flex gap-1.5 shrink-0">
                  <button
                    class="btn-secondary btn-sm"
                    :disabled="syncingCodename === remote.codename"
                    @click="handleSyncRemote(remote.codename)"
                  >
                    {{ syncingCodename === remote.codename ? 'Syncing...' : 'Sync' }}
                  </button>
                  <button class="btn-secondary btn-sm" @click="startEditRemote(remote)">Edit</button>
                  <button class="btn-danger btn-sm" @click="handleDeleteRemote(remote.codename, remote.assigned_spaces)">Delete</button>
                </div>
              </div>
            </template>
          </div>
        </div>

        <div v-if="remoteSyncMessage" class="text-sm mt-2" :class="remoteSyncMessage.includes('failed') ? 'text-red-500' : 'text-emerald-600'">
          {{ remoteSyncMessage }}
        </div>

        <div v-if="showNewForm" class="border border-admin-border rounded-lg p-4 mt-3 space-y-3">
          <FormField label="Codename" hint="Alphanumeric, hyphens, underscores">
            <input v-model="newCodename" type="text" class="input-base" placeholder="public">
          </FormField>
          <FormField label="Remote URL">
            <input v-model="newRemoteUrl" type="text" class="input-base font-mono" placeholder="https://codeberg.org/user/content.git">
          </FormField>
          <FormField label="Authentication">
            <SearchSelect v-model="newAuthMethod" :options="authOptions" />
          </FormField>
          <template v-if="newAuthMethod === 'token'">
            <FormField label="Username">
              <input v-model="newUsername" type="text" class="input-base">
            </FormField>
            <FormField label="Token">
              <input v-model="newToken" type="password" class="input-base font-mono">
            </FormField>
          </template>
          <div class="flex gap-2">
            <button class="btn-primary btn-sm" :disabled="creating || !newCodename || !newRemoteUrl" @click="handleCreateRemote">
              {{ creating ? 'Creating...' : 'Create' }}
            </button>
            <button class="btn-secondary btn-sm" @click="showNewForm = false">Cancel</button>
          </div>
        </div>

        <button v-if="!showNewForm" class="btn-secondary btn-sm mt-3" @click="showNewForm = true">
          Add Remote
        </button>
      </SectionCard>

      <!-- Remote Backup -->
      <SectionCard title="Remote Backup">
        <div class="space-y-3.5">
          <FormField label="Remote URL" hint="HTTPS URL of your git repository">
            <input
              v-model="remoteUrl"
              type="text"
              placeholder="https://codeberg.org/user/my-site.git"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Authentication">
            <SearchSelect v-model="authMethod" :options="authOptions" placeholder="Select auth..." />
          </FormField>

          <template v-if="authMethod === 'token'">
            <FormField label="Username">
              <input
                v-model="username"
                type="text"
                placeholder="your-username"
                class="input-base"
              >
            </FormField>

            <FormField label="Token" :hint="config?.has_token ? 'A token is already saved. Enter a new one to replace it.' : undefined">
              <input
                v-model="token"
                type="password"
                :placeholder="config?.has_token ? '********' : 'ghp_... or your access token'"
                class="input-base font-mono"
              >
            </FormField>
          </template>

          <!-- Sync status -->
          <div v-if="status && status.remote_configured" class="text-xs text-admin-muted flex items-center gap-1.5">
            <span v-if="status.unpushed_count > 0" class="inline-block w-1.5 h-1.5 rounded-full bg-amber-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-if="status.unpushed_count > 0">{{ status.unpushed_count }} version{{ status.unpushed_count === 1 ? '' : 's' }} not yet synced</span>
            <span v-else>All synced</span>
          </div>
          <div v-else-if="status && !status.remote_configured" class="text-xs text-admin-muted">
            No remote configured
          </div>
        </div>
      </SectionCard>

      <!-- Sync action -->
      <div v-if="status?.remote_configured" class="flex items-center gap-3">
        <button
          class="btn-secondary flex items-center gap-1.5"
          :disabled="syncing || !status?.remote_configured"
          @click="handleSync"
        >
          <div v-if="syncing" class="i-carbon-renew text-base animate-spin"></div>
          {{ syncing ? 'Syncing...' : 'Sync Now' }}
        </button>

        <span v-if="syncMessage" class="text-sm text-emerald-600">{{ syncMessage }}</span>
        <span v-if="syncError" class="text-sm text-red-500">{{ syncError }}</span>
      </div>
    </div>
  </template>
</template>
