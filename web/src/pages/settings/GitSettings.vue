<script setup lang="ts">
import { ref, computed, onBeforeUnmount } from 'vue'
import { getGitStatus, getGitConfig, updateGitConfig, syncToRemote } from '../../api/client'
import type { GitStatus, GitConfigResponse } from '../../api/types'
import { useSaveState } from '../../composables/useSaveState'
import { usePageLoad } from '../../composables/usePageLoad'
import { useFormSnapshot } from '../../composables/useFormSnapshot'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '../../components/ui/LoadingPlaceholder.vue'
import FormField from '../../components/ui/FormField.vue'
import SectionCard from '../../components/ui/SectionCard.vue'
import SearchSelect from '../../components/SearchSelect.vue'

const status = ref<GitStatus | null>(null)
const config = ref<GitConfigResponse | null>(null)

const enabled = ref(false)
const remoteUrl = ref('')
const authMethod = ref('none')
const username = ref('')
const token = ref('')

const { saving, saveStatus, error, save } = useSaveState()
const { isDirty: formDirty, takeSnapshot } = useFormSnapshot(() => [
  enabled.value, remoteUrl.value, authMethod.value, username.value,
])
const isDirty = computed(() => formDirty.value || token.value !== '')
const syncing = ref(false)
const syncMessage = ref('')
const syncError = ref('')

const authOptions = [
  { name: 'None', slug: 'none' },
  { name: 'Personal Access Token', slug: 'token' },
]

const { loading } = usePageLoad(async () => {
  const [s, c] = await Promise.all([getGitStatus(), getGitConfig()])
  status.value = s
  config.value = c
  enabled.value = c.enabled
  remoteUrl.value = c.remote_url ?? ''
  authMethod.value = c.auth_method ?? 'none'
  username.value = c.username ?? ''
  takeSnapshot()
}, error)

function saveConfig() {
  save(async () => {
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
  })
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
  } catch (e: any) {
    syncError.value = e.message || 'Sync failed'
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
              class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
            >
            <div>
              <span class="text-sm text-gray-900">Automatically save versions when content changes</span>
              <p class="text-xs text-gray-400 mt-0.5">Every time you create, edit, or delete content, a version snapshot is saved</p>
            </div>
          </label>

          <div v-if="status" class="text-xs text-gray-500 flex items-center gap-1.5">
            <span v-if="status.initialized" class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-gray-300"></span>
            <span v-if="status.initialized">{{ status.total_versions }} version{{ status.total_versions === 1 ? '' : 's' }} saved</span>
            <span v-else>Not initialized</span>
          </div>
        </div>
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
          <div v-if="status && status.remote_configured" class="text-xs text-gray-500 flex items-center gap-1.5">
            <span v-if="status.unpushed_count > 0" class="inline-block w-1.5 h-1.5 rounded-full bg-amber-400"></span>
            <span v-else class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
            <span v-if="status.unpushed_count > 0">{{ status.unpushed_count }} version{{ status.unpushed_count === 1 ? '' : 's' }} not yet synced</span>
            <span v-else>All synced</span>
          </div>
          <div v-else-if="status && !status.remote_configured" class="text-xs text-gray-400">
            No remote configured
          </div>
        </div>
      </SectionCard>

      <!-- Actions -->
      <div class="flex items-center gap-3">
        <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="saveConfig">
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>

        <button
          v-if="status?.remote_configured"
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
