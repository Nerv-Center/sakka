<script setup lang="ts">
import { ref, computed, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  getGitStatus, getGitConfig, updateGitConfig, syncToRemote,
  listGitRemotes, createGitRemote, updateGitRemote, deleteGitRemote,
  syncGitRemote, getGitRemoteStatuses,
} from '@/api/client'
import type { GitStatus, GitConfigResponse, GitRemoteInfo, GitRemoteStatus } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { INSTANCE_SCOPE } from '@/settings/scope'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SettingRow from '@/components/settings/SettingRow.vue'
import SecretInput from '@/components/ui/SecretInput.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const status = ref<GitStatus | null>(null)
const config = ref<GitConfigResponse | null>(null)

const error = ref('')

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
    error.value = toErrorMessage(e, 'Could not create remote. Try again.')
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
    error.value = toErrorMessage(e, 'Could not update remote. Try again.')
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
      error.value = toErrorMessage(e, 'Could not delete remote. Try again.')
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
}

const syncing = ref(false)
const syncMessage = ref('')
const syncError = ref('')

const authOptions = computed(() => [
  { name: t('settings.gitSettings.auth.none'), slug: 'none' },
  { name: t('settings.gitSettings.auth.token'), slug: 'token' },
])

const { loading } = usePageLoad(loadConfig, error)

// The backend applies a partial payload by loading and saving the whole TOML
// config. Serialize row writes so two independently-busy rows cannot race that
// read/modify/write transaction and lose one another's field.
let gitConfigWriteQueue: Promise<void> = Promise.resolve()

async function commitGitField(patch: Parameters<typeof updateGitConfig>[0]) {
  const write = gitConfigWriteQueue
    .catch(() => {})
    .then(async () => { config.value = await updateGitConfig(patch) })
  gitConfigWriteQueue = write
  await write
}

function refreshGitStatus() {
  void getGitStatus().then(next => { status.value = next }).catch(() => {})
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
    <div class="max-w-3xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Version History -->
      <SectionCard :title="t('settings.gitSettings.versionHistory.title')">
        <div class="space-y-3.5">
          <SettingRow
            key-name="git.enabled"
            control="toggle"
            :scope="INSTANCE_SCOPE"
            :initial-value="config?.enabled ?? false"
            :label="t('settings.gitSettings.versionHistory.autoSaveLabel')"
            :commit-fn="next => commitGitField({ enabled: next === true })"
            @committed="refreshGitStatus"
          />

          <div v-if="status" class="text-xs text-admin-muted flex items-center gap-1.5">
            <span v-if="status.initialized" class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-admin-muted"></span>
            <span v-if="status.initialized">{{ status.total_versions }} {{ status.total_versions === 1 ? t('settings.gitSettings.versionHistory.version') : t('settings.gitSettings.versionHistory.versions') }} {{ t('settings.gitSettings.versionHistory.saved') }}</span>
            <span v-else>{{ t('settings.gitSettings.versionHistory.notInitialized') }}</span>
          </div>
        </div>
      </SectionCard>

      <!-- Content Remotes -->
      <SectionCard data-setting-id="git-remotes" :title="t('settings.gitSettings.remotes.title')">
        <div v-if="remotes.length" class="space-y-3">
          <div v-for="remote in remotes" :key="remote.codename" class="border border-admin-border rounded-lg p-4">
            <template v-if="editingCodename === remote.codename">
              <div>
                <div class="font-medium text-sm pb-2">{{ remote.codename }}</div>
                <FormField layout="row" :label="t('settings.gitSettings.remotes.remoteUrlLabel')">
                  <input v-model="editUrl" type="text" class="input-base font-mono">
                </FormField>
                <FormField v-slot="{ labelId }" layout="row" :label="t('settings.gitSettings.remotes.authLabel')">
                  <SearchSelect v-model="editAuthMethod" :options="authOptions" :aria-labelledby="labelId" />
                </FormField>
                <template v-if="editAuthMethod === 'token'">
                  <FormField layout="row" :label="t('settings.gitSettings.remotes.usernameLabel')">
                    <input v-model="editUsername" type="text" class="input-base">
                  </FormField>
                  <FormField layout="row" :label="t('settings.gitSettings.remotes.tokenLabel')" :hint="remote.has_token ? t('settings.gitSettings.remotes.tokenKeepHint') : undefined">
                    <input v-model="editToken" type="password" class="input-base font-mono">
                  </FormField>
                </template>
                <div class="flex justify-end gap-2 pt-3 border-t border-admin-border">
                  <button class="btn-secondary btn-sm" @click="editingCodename = null">{{ t('settings.gitSettings.remotes.cancel') }}</button>
                  <button class="btn-primary btn-sm" @click="saveEditRemote">{{ t('settings.gitSettings.remotes.save') }}</button>
                </div>
              </div>
            </template>
            <template v-else>
              <div class="flex items-center justify-between gap-4">
                <div class="min-w-0">
                  <div class="font-medium text-sm">{{ remote.codename }}</div>
                  <div class="text-xs text-admin-muted font-mono truncate">{{ remote.remote_url }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">
                    {{ remote.assigned_spaces }} {{ remote.assigned_spaces === 1 ? t('settings.gitSettings.remotes.space') : t('settings.gitSettings.remotes.spaces') }}<template v-if="getRemoteStatus(remote.codename)?.unpushed_count">, {{ getRemoteStatus(remote.codename)!.unpushed_count }} {{ t('settings.gitSettings.remotes.unpushed') }}</template>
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

        <div v-if="remoteSyncMessage" class="text-sm mt-2" :class="remoteSyncMessage.includes('failed') ? 'text-admin-danger-text' : 'text-admin-success-text'">
          {{ remoteSyncMessage }}
        </div>

        <div v-if="showNewForm" class="border border-admin-border rounded-lg p-4 mt-3">
          <FormField layout="row" :label="t('settings.gitSettings.remotes.codenameLabel')" :hint="t('settings.gitSettings.remotes.codenameHint')">
            <input v-model="newCodename" type="text" class="input-base" :placeholder="t('settings.gitSettings.remotes.codenamePlaceholder')">
          </FormField>
          <FormField layout="row" :label="t('settings.gitSettings.remotes.remoteUrlLabel')">
            <input v-model="newRemoteUrl" type="text" class="input-base font-mono" :placeholder="t('settings.gitSettings.remotes.remoteUrlPlaceholder')">
          </FormField>
          <FormField v-slot="{ labelId }" layout="row" :label="t('settings.gitSettings.remotes.authLabel')">
            <SearchSelect v-model="newAuthMethod" :options="authOptions" :aria-labelledby="labelId" />
          </FormField>
          <template v-if="newAuthMethod === 'token'">
            <FormField layout="row" :label="t('settings.gitSettings.remotes.usernameLabel')">
              <input v-model="newUsername" type="text" class="input-base">
            </FormField>
            <FormField layout="row" :label="t('settings.gitSettings.remotes.tokenLabel')">
              <input v-model="newToken" type="password" class="input-base font-mono">
            </FormField>
          </template>
          <div class="flex justify-end gap-2 pt-3 border-t border-admin-border">
            <button class="btn-secondary btn-sm" @click="showNewForm = false">{{ t('settings.gitSettings.remotes.cancel') }}</button>
            <button class="btn-primary btn-sm" :disabled="creating || !newCodename || !newRemoteUrl" @click="handleCreateRemote">
              {{ creating ? t('settings.gitSettings.remotes.creating') : t('settings.gitSettings.remotes.create') }}
            </button>
          </div>
        </div>

        <button v-if="!showNewForm" class="btn-secondary btn-sm mt-3" @click="showNewForm = true">
          {{ t('settings.gitSettings.remotes.addRemote') }}
        </button>
      </SectionCard>

      <!-- Remote Backup -->
      <SectionCard data-setting-id="git-backup" :title="t('settings.gitSettings.backup.title')">
        <div class="space-y-3.5">
          <SettingRow
            key-name="git.remote_url"
            control="text"
            :scope="INSTANCE_SCOPE"
            :initial-value="config?.remote_url ?? ''"
            :label="t('settings.gitSettings.backup.remoteUrlLabel')"
            :description="t('settings.gitSettings.backup.remoteUrlHint')"
            :placeholder="t('settings.gitSettings.backup.remoteUrlPlaceholder')"
            format="mono"
            :commit-fn="next => commitGitField({ remote_url: String(next ?? '') })"
            @committed="refreshGitStatus"
          />

          <SettingRow
            key-name="git.auth_method"
            control="text"
            commit-mode="atomic"
            :scope="INSTANCE_SCOPE"
            :initial-value="config?.auth_method ?? 'none'"
            :label="t('settings.gitSettings.remotes.authLabel')"
            :commit-fn="next => commitGitField({ auth_method: String(next) })"
            @committed="refreshGitStatus"
          >
            <template #default="{ value, commit, disabled }">
              <SearchSelect
                :model-value="String(value)"
                :options="authOptions"
                :placeholder="t('settings.gitSettings.backup.selectAuth')"
                :disabled="disabled"
                :searchable="false"
                :clearable="false"
                @update:model-value="commit"
              />
            </template>
          </SettingRow>

          <template v-if="config?.auth_method === 'token'">
            <SettingRow
              key-name="git.username"
              control="text"
              :scope="INSTANCE_SCOPE"
              :initial-value="config?.username ?? ''"
              :label="t('settings.gitSettings.remotes.usernameLabel')"
              :placeholder="t('settings.gitSettings.backup.usernamePlaceholder')"
              :commit-fn="next => commitGitField({ username: String(next ?? '') })"
              @committed="refreshGitStatus"
            />

            <SettingRow
              :key="`git-token-${config?.has_token ? 'set' : 'unset'}`"
              key-name="git.token"
              control="text"
              commit-mode="atomic"
              :scope="INSTANCE_SCOPE"
              :initial-value="config?.has_token ? 'set' : ''"
              :label="t('settings.gitSettings.remotes.tokenLabel')"
              :description="config?.has_token ? t('settings.gitSettings.backup.tokenReplaceHint') : ''"
              :commit-fn="next => commitGitField({ token: String(next) })"
              @committed="refreshGitStatus"
            >
              <template #default="{ commit, busy }">
                <SecretInput
                  inline
                  :label="t('settings.gitSettings.remotes.tokenLabel')"
                  :is-set="config?.has_token ?? false"
                  :hint="config?.has_token ? t('settings.gitSettings.backup.tokenReplaceHint') : undefined"
                  :placeholder="t('settings.gitSettings.backup.tokenPlaceholder')"
                  :loading="busy"
                  @set="commit"
                  @clear="commit('')"
                />
              </template>
            </SettingRow>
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

        <span v-if="syncMessage" class="text-sm text-admin-success-text">{{ syncMessage }}</span>
        <span v-if="syncError" class="text-sm text-admin-danger-text">{{ syncError }}</span>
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
