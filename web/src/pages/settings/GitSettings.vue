<script setup lang="ts">
import { ref, computed, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  getGitStatus, getGitConfig, updateGitConfig, syncToRemote,
  listGitRemotes, createGitRemote, updateGitRemote, deleteGitRemote,
  syncGitRemote, getGitRemoteStatuses,
} from '@/api/client'
import type { GitStatus, GitConfigResponse, GitRemoteInfo, GitRemoteStatus } from '@/api/types'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useConfirmAction } from '@/composables/useConfirmAction'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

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

const deleteRemoteAction = useConfirmAction<{ codename: string; assignedSpaces: number }>()

function askDeleteRemote(codename: string, assignedSpaces: number) {
  deleteRemoteAction.request({ codename, assignedSpaces })
}

async function executeDeleteRemote() {
  await deleteRemoteAction.execute(async ({ codename }) => {
    try {
      await deleteGitRemote(codename)
      remotes.value = remotes.value.filter(r => r.codename !== codename)
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Failed to delete remote')
      throw e
    }
  })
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

const authOptions = computed(() => [
  { name: t('settings.gitSettings.auth.none'), slug: 'none' },
  { name: t('settings.gitSettings.auth.token'), slug: 'token' },
])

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
  <LoadingPlaceholder v-if="loading" :text="t('settings.gitSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Version History -->
      <SectionCard :title="t('settings.gitSettings.versionHistory.title')">
        <div class="space-y-3.5">
          <div class="flex items-center justify-between" data-setting-id="git-autosave">
            <div>
              <span class="text-sm text-admin-fg">{{ t('settings.gitSettings.versionHistory.autoSaveLabel') }}</span>
              <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.gitSettings.versionHistory.autoSaveHint') }}</p>
            </div>
            <ToggleSwitch v-model="enabled" :aria-label="t('settings.gitSettings.versionHistory.autoSaveLabel')" />
          </div>

          <div v-if="status" class="text-xs text-admin-muted flex items-center gap-1.5">
            <span v-if="status.initialized" class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-admin-muted"></span>
            <span v-if="status.initialized">{{ status.total_versions }} {{ status.total_versions === 1 ? t('settings.gitSettings.versionHistory.version') : t('settings.gitSettings.versionHistory.versions') }} {{ t('settings.gitSettings.versionHistory.saved') }}</span>
            <span v-else>{{ t('settings.gitSettings.versionHistory.notInitialized') }}</span>
          </div>
        </div>
      </SectionCard>

      <!-- Content Remotes -->
      <SectionCard data-setting-id="git-remotes" :title="t('settings.gitSettings.remotes.title')" :description="t('settings.gitSettings.remotes.description')">
        <div v-if="remotes.length" class="space-y-3">
          <div v-for="remote in remotes" :key="remote.codename" class="border border-admin-border rounded-lg p-4">
            <template v-if="editingCodename === remote.codename">
              <div class="space-y-3">
                <div class="font-medium text-sm">{{ remote.codename }}</div>
                <FormField :label="t('settings.gitSettings.remotes.remoteUrlLabel')">
                  <input v-model="editUrl" type="text" class="input-base font-mono">
                </FormField>
                <FormField :label="t('settings.gitSettings.remotes.authLabel')">
                  <SearchSelect v-model="editAuthMethod" :options="authOptions" />
                </FormField>
                <template v-if="editAuthMethod === 'token'">
                  <FormField :label="t('settings.gitSettings.remotes.usernameLabel')">
                    <input v-model="editUsername" type="text" class="input-base">
                  </FormField>
                  <FormField :label="t('settings.gitSettings.remotes.tokenLabel')" :hint="remote.has_token ? t('settings.gitSettings.remotes.tokenKeepHint') : undefined">
                    <input v-model="editToken" type="password" class="input-base font-mono">
                  </FormField>
                </template>
                <div class="flex gap-2">
                  <button class="btn-primary btn-sm" @click="saveEditRemote">{{ t('settings.gitSettings.remotes.save') }}</button>
                  <button class="btn-secondary btn-sm" @click="editingCodename = null">{{ t('settings.gitSettings.remotes.cancel') }}</button>
                </div>
              </div>
            </template>
            <template v-else>
              <div class="flex items-center justify-between gap-4">
                <div class="min-w-0">
                  <div class="font-medium text-sm">{{ remote.codename }}</div>
                  <div class="text-xs text-admin-muted font-mono truncate">{{ remote.remote_url }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">
                    {{ remote.assigned_spaces }} {{ remote.assigned_spaces === 1 ? t('settings.gitSettings.remotes.space') : t('settings.gitSettings.remotes.spaces') }}
                    <template v-if="getRemoteStatus(remote.codename)?.unpushed_count">
                      &middot; {{ getRemoteStatus(remote.codename)!.unpushed_count }} {{ t('settings.gitSettings.remotes.unpushed') }}
                    </template>
                  </div>
                </div>
                <div class="flex gap-1.5 shrink-0">
                  <button
                    class="btn-secondary btn-sm"
                    :disabled="syncingCodename === remote.codename"
                    @click="handleSyncRemote(remote.codename)"
                  >
                    {{ syncingCodename === remote.codename ? t('settings.gitSettings.remotes.syncing') : t('settings.gitSettings.remotes.sync') }}
                  </button>
                  <button class="btn-secondary btn-sm" @click="startEditRemote(remote)">{{ t('settings.gitSettings.remotes.edit') }}</button>
                  <button class="btn-danger btn-sm" @click="askDeleteRemote(remote.codename, remote.assigned_spaces)">{{ t('settings.gitSettings.remotes.delete') }}</button>
                </div>
              </div>
            </template>
          </div>
        </div>

        <div v-if="remoteSyncMessage" class="text-sm mt-2" :class="remoteSyncMessage.includes('failed') ? 'text-red-500' : 'text-emerald-600'">
          {{ remoteSyncMessage }}
        </div>

        <div v-if="showNewForm" class="border border-admin-border rounded-lg p-4 mt-3 space-y-3">
          <FormField :label="t('settings.gitSettings.remotes.codenameLabel')" :hint="t('settings.gitSettings.remotes.codenameHint')">
            <input v-model="newCodename" type="text" class="input-base" :placeholder="t('settings.gitSettings.remotes.codenamePlaceholder')">
          </FormField>
          <FormField :label="t('settings.gitSettings.remotes.remoteUrlLabel')">
            <input v-model="newRemoteUrl" type="text" class="input-base font-mono" :placeholder="t('settings.gitSettings.remotes.remoteUrlPlaceholder')">
          </FormField>
          <FormField :label="t('settings.gitSettings.remotes.authLabel')">
            <SearchSelect v-model="newAuthMethod" :options="authOptions" />
          </FormField>
          <template v-if="newAuthMethod === 'token'">
            <FormField :label="t('settings.gitSettings.remotes.usernameLabel')">
              <input v-model="newUsername" type="text" class="input-base">
            </FormField>
            <FormField :label="t('settings.gitSettings.remotes.tokenLabel')">
              <input v-model="newToken" type="password" class="input-base font-mono">
            </FormField>
          </template>
          <div class="flex gap-2">
            <button class="btn-primary btn-sm" :disabled="creating || !newCodename || !newRemoteUrl" @click="handleCreateRemote">
              {{ creating ? t('settings.gitSettings.remotes.creating') : t('settings.gitSettings.remotes.create') }}
            </button>
            <button class="btn-secondary btn-sm" @click="showNewForm = false">{{ t('settings.gitSettings.remotes.cancel') }}</button>
          </div>
        </div>

        <button v-if="!showNewForm" class="btn-secondary btn-sm mt-3" @click="showNewForm = true">
          {{ t('settings.gitSettings.remotes.addRemote') }}
        </button>
      </SectionCard>

      <!-- Remote Backup -->
      <SectionCard data-setting-id="git-backup" :title="t('settings.gitSettings.backup.title')">
        <div class="space-y-3.5">
          <FormField :label="t('settings.gitSettings.backup.remoteUrlLabel')" :hint="t('settings.gitSettings.backup.remoteUrlHint')">
            <input
              v-model="remoteUrl"
              type="text"
              :placeholder="t('settings.gitSettings.backup.remoteUrlPlaceholder')"
              class="input-base font-mono"
            >
          </FormField>

          <FormField :label="t('settings.gitSettings.remotes.authLabel')">
            <SearchSelect v-model="authMethod" :options="authOptions" :placeholder="t('settings.gitSettings.backup.selectAuth')" />
          </FormField>

          <template v-if="authMethod === 'token'">
            <FormField :label="t('settings.gitSettings.remotes.usernameLabel')">
              <input
                v-model="username"
                type="text"
                :placeholder="t('settings.gitSettings.backup.usernamePlaceholder')"
                class="input-base"
              >
            </FormField>

            <FormField :label="t('settings.gitSettings.remotes.tokenLabel')" :hint="config?.has_token ? t('settings.gitSettings.backup.tokenReplaceHint') : undefined">
              <input
                v-model="token"
                type="password"
                :placeholder="config?.has_token ? '********' : t('settings.gitSettings.backup.tokenPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>
          </template>

          <!-- Sync status -->
          <div v-if="status && status.remote_configured" class="text-xs text-admin-muted flex items-center gap-1.5">
            <span v-if="status.unpushed_count > 0" class="inline-block w-1.5 h-1.5 rounded-full bg-amber-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-if="status.unpushed_count > 0">{{ status.unpushed_count }} {{ status.unpushed_count === 1 ? t('settings.gitSettings.backup.version') : t('settings.gitSettings.backup.versions') }} {{ t('settings.gitSettings.backup.notSynced') }}</span>
            <span v-else>{{ t('settings.gitSettings.backup.allSynced') }}</span>
          </div>
          <div v-else-if="status && !status.remote_configured" class="text-xs text-admin-muted">
            {{ t('settings.gitSettings.backup.noRemote') }}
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
          {{ syncing ? t('settings.gitSettings.backup.syncing') : t('settings.gitSettings.backup.syncNow') }}
        </button>

        <span v-if="syncMessage" class="text-sm text-emerald-600">{{ syncMessage }}</span>
        <span v-if="syncError" class="text-sm text-red-500">{{ syncError }}</span>
      </div>
    </div>

    <ConfirmModal
      v-if="deleteRemoteAction.pending.value"
      :title="t('settings.gitSettings.remotes.deleteConfirmTitle')"
      :message="deleteRemoteAction.pending.value.assignedSpaces > 0
        ? t('settings.gitSettings.remotes.deleteConfirmSpaces', { codename: deleteRemoteAction.pending.value.codename, count: deleteRemoteAction.pending.value.assignedSpaces })
        : t('settings.gitSettings.remotes.deleteConfirm', { codename: deleteRemoteAction.pending.value.codename })"
      :confirm-label="t('settings.gitSettings.remotes.delete')"
      :loading="deleteRemoteAction.loading.value"
      variant="danger"
      @confirm="executeDeleteRemote"
      @cancel="deleteRemoteAction.cancel"
    />
  </template>
</template>
