<script setup lang="ts">
import { ref, computed } from 'vue'
import { getMediaConfig, upsertBackendConfig, deleteBackendConfig, migrateMedia } from '@/api/client'
import type { MediaConfigResponse, BackendConfigResponse } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const config = ref<MediaConfigResponse | null>(null)
const error = ref('')
const saving = ref(false)

// Editing state for each backend
const editing = ref<Record<string, {
  type: string
  endpoint: string
  bucket: string
  region: string
  publicUrl: string
  accessKey: string
  secretKey: string
  pathStyle: boolean
}>>({})

// New backend form
const showNewForm = ref(false)
const newName = ref('')
const newType = ref('s3')

async function loadConfig() {
  const c = await getMediaConfig()
  config.value = c
  // Init editing state per backend
  const ed: typeof editing.value = {}
  for (const b of c.backends) {
    ed[b.name] = {
      type: b.type,
      endpoint: b.endpoint ?? '',
      bucket: b.bucket ?? '',
      region: b.region ?? '',
      publicUrl: b.public_url ?? '',
      accessKey: '',
      secretKey: '',
      pathStyle: b.path_style,
    }
  }
  editing.value = ed
}

const { loading } = usePageLoad(loadConfig, error)

const backendTypeOptions = computed(() => [
  { name: 'Local filesystem', slug: 'local' },
  ...(config.value?.s3_available ? [{ name: 'S3-compatible storage', slug: 's3' }] : []),
])

async function saveBackend(name: string) {
  const ed = editing.value[name]
  if (!ed) return
  saving.value = true
  try {
    config.value = await upsertBackendConfig({
      name,
      type: ed.type,
      endpoint: ed.endpoint || undefined,
      bucket: ed.bucket || undefined,
      region: ed.region || undefined,
      access_key: ed.accessKey || undefined,
      secret_key: ed.secretKey || undefined,
      public_url: ed.publicUrl || undefined,
      path_style: ed.pathStyle,
    })
    // Re-init editing state after save
    const b = config.value.backends.find(b => b.name === name)
    if (b) {
      editing.value[name] = {
        type: b.type,
        endpoint: b.endpoint ?? '',
        bucket: b.bucket ?? '',
        region: b.region ?? '',
        publicUrl: b.public_url ?? '',
        accessKey: '',
        secretKey: '',
        pathStyle: b.path_style,
      }
    }
  } catch (e: any) {
    error.value = e.message || 'Failed to save backend'
  } finally {
    saving.value = false
  }
}

async function removeBackend(name: string) {
  if (!confirm(`Remove backend "${name}"? Files stored on this backend will become inaccessible.`)) return
  saving.value = true
  try {
    config.value = await deleteBackendConfig({ name })
    delete editing.value[name]
  } catch (e: any) {
    error.value = e.message || 'Failed to remove backend'
  } finally {
    saving.value = false
  }
}

async function addBackend() {
  if (!newName.value.trim()) return
  saving.value = true
  try {
    config.value = await upsertBackendConfig({
      name: newName.value.trim(),
      type: newType.value,
    })
    // Add editing state for the new backend
    const b = config.value.backends.find(b => b.name === newName.value.trim())
    if (b) {
      editing.value[b.name] = {
        type: b.type,
        endpoint: b.endpoint ?? '',
        bucket: b.bucket ?? '',
        region: b.region ?? '',
        publicUrl: b.public_url ?? '',
        accessKey: '',
        secretKey: '',
        pathStyle: b.path_style,
      }
    }
    newName.value = ''
    showNewForm.value = false
  } catch (e: any) {
    error.value = e.message || 'Failed to add backend'
  } finally {
    saving.value = false
  }
}

function backendInfo(b: BackendConfigResponse): BackendConfigResponse {
  return b
}

// --- Migration ---
const migrateSource = ref('')
const migrateDest = ref('')
const migrateDeleteSource = ref(false)
const migrating = ref(false)
const migrateResult = ref<{ migrated: number; failed: { filename: string; error: string }[] } | null>(null)

const hasMultipleBackends = computed(() => (config.value?.backends.length ?? 0) >= 2)

const migrateBackendOptions = computed(() =>
  (config.value?.backends ?? []).map(b => ({ name: b.name, slug: b.name }))
)

async function runMigration() {
  if (!migrateSource.value || !migrateDest.value) return
  migrating.value = true
  migrateResult.value = null
  error.value = ''
  try {
    const result = await migrateMedia(migrateSource.value, migrateDest.value, {
      deleteSource: migrateDeleteSource.value,
    })
    migrateResult.value = result
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Migration failed')
  } finally {
    migrating.value = false
  }
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" text="Loading media settings..." />

  <template v-else-if="config">
    <div class="max-w-xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Backend Cards -->
      <SectionCard
        v-for="b in config.backends"
        :key="b.name"
        :title="b.name"
      >
        <template #actions>
          <span class="text-[10px] px-1.5 py-0.5 rounded bg-gray-100 text-gray-500 uppercase tracking-wide">
            {{ b.type }}
          </span>
          <span
            v-if="b.name === config.default_backend"
            class="text-[10px] px-1.5 py-0.5 rounded bg-indigo-50 text-indigo-600 uppercase tracking-wide"
          >
            default
          </span>
        </template>

        <div class="space-y-3.5">
          <FormField label="Type">
            <SearchSelect
              v-model="editing[b.name].type"
              :options="backendTypeOptions"
              placeholder="Select type..."
            />
          </FormField>

          <template v-if="editing[b.name].type === 's3'">
            <FormField label="Endpoint" hint="S3-compatible endpoint URL">
              <input
                v-model="editing[b.name].endpoint"
                type="text"
                placeholder="https://s3.amazonaws.com"
                class="input-base font-mono"
              >
            </FormField>

            <FormField label="Bucket">
              <input
                v-model="editing[b.name].bucket"
                type="text"
                placeholder="my-media"
                class="input-base font-mono"
              >
            </FormField>

            <FormField label="Region" hint="Leave empty for us-east-1">
              <input
                v-model="editing[b.name].region"
                type="text"
                placeholder="us-east-1"
                class="input-base font-mono"
              >
            </FormField>

            <FormField label="Public URL" hint="Base URL for accessing files (e.g. CDN URL)">
              <input
                v-model="editing[b.name].publicUrl"
                type="text"
                placeholder="https://cdn.example.com"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              label="Access Key"
              :hint="backendInfo(b).has_access_key ? 'A key is already saved. Enter a new one to replace it.' : undefined"
            >
              <input
                v-model="editing[b.name].accessKey"
                type="password"
                :placeholder="backendInfo(b).has_access_key ? '********' : 'AKIA...'"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              label="Secret Key"
              :hint="backendInfo(b).has_secret_key ? 'A key is already saved. Enter a new one to replace it.' : undefined"
            >
              <input
                v-model="editing[b.name].secretKey"
                type="password"
                :placeholder="backendInfo(b).has_secret_key ? '********' : 'wJal...'"
                class="input-base font-mono"
              >
            </FormField>

            <label class="flex items-center gap-3 cursor-pointer">
              <input
                v-model="editing[b.name].pathStyle"
                type="checkbox"
                class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
              >
              <div>
                <span class="text-sm text-gray-900">Path-style access</span>
                <p class="text-xs text-gray-400 mt-0.5">Required for MinIO and some S3-compatible providers</p>
              </div>
            </label>
          </template>

          <div class="flex gap-2 pt-1">
            <button
              class="btn-primary text-xs"
              :disabled="saving"
              @click="saveBackend(b.name)"
            >
              Save
            </button>
            <button
              v-if="config.backends.length > 1"
              class="btn-danger text-xs"
              :disabled="saving"
              @click="removeBackend(b.name)"
            >
              Remove
            </button>
          </div>
        </div>
      </SectionCard>

      <!-- Add Backend -->
      <div v-if="!showNewForm">
        <button
          class="text-xs text-indigo-500 hover:text-indigo-600"
          @click="showNewForm = true"
        >
          + Add backend
        </button>
      </div>
      <SectionCard v-else title="New Backend">
        <div class="space-y-3.5">
          <FormField label="Name" hint="Alphanumeric, hyphens, underscores (e.g. wasabi, archive)">
            <input
              v-model="newName"
              type="text"
              placeholder="wasabi"
              class="input-base font-mono"
            >
          </FormField>
          <FormField label="Type">
            <SearchSelect v-model="newType" :options="backendTypeOptions" placeholder="Select type..." />
          </FormField>
          <div class="flex gap-2 pt-1">
            <button class="btn-primary text-xs" :disabled="saving || !newName.trim()" @click="addBackend">
              Add
            </button>
            <button class="text-xs text-gray-400 hover:text-gray-600" @click="showNewForm = false">
              Cancel
            </button>
          </div>
        </div>
      </SectionCard>

      <!-- Migration -->
      <SectionCard v-if="hasMultipleBackends" title="Migrate Files">
        <p class="text-xs text-gray-400 -mt-3 mb-4">
          Copy all files from one backend to another. Useful when switching storage providers.
        </p>

        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="From">
                <SearchSelect v-model="migrateSource" :options="migrateBackendOptions" placeholder="Source backend" />
              </FormField>
            </div>
            <div class="flex items-center pt-5 text-gray-300">
              <div class="i-carbon-arrow-right text-lg" />
            </div>
            <div class="flex-1">
              <FormField label="To">
                <SearchSelect v-model="migrateDest" :options="migrateBackendOptions" placeholder="Destination backend" />
              </FormField>
            </div>
          </div>

          <label class="flex items-center gap-3 cursor-pointer">
            <input
              v-model="migrateDeleteSource"
              type="checkbox"
              class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
            >
            <div>
              <span class="text-sm text-gray-900">Delete from source after transfer</span>
              <p class="text-xs text-gray-400 mt-0.5">Remove files from the source backend once copied successfully.</p>
            </div>
          </label>

          <div class="flex items-center gap-3">
            <button
              class="btn-primary text-xs"
              :disabled="migrating || !migrateSource || !migrateDest || migrateSource === migrateDest"
              @click="runMigration"
            >
              {{ migrating ? 'Migrating...' : 'Migrate' }}
            </button>
            <span v-if="migrateSource === migrateDest && migrateSource" class="text-xs text-orange-400">
              Source and destination must be different
            </span>
          </div>

          <!-- Result -->
          <div v-if="migrateResult" class="rounded-lg p-3 text-sm" :class="migrateResult.failed.length ? 'bg-amber-50 border border-amber-200' : 'bg-green-50 border border-green-200'">
            <p :class="migrateResult.failed.length ? 'text-amber-800' : 'text-green-800'">
              {{ migrateResult.migrated }} file{{ migrateResult.migrated === 1 ? '' : 's' }} migrated
              <template v-if="migrateResult.failed.length">
                · {{ migrateResult.failed.length }} failed
              </template>
            </p>
            <ul v-if="migrateResult.failed.length" class="mt-2 space-y-1">
              <li v-for="f in migrateResult.failed" :key="f.filename" class="text-xs text-amber-700">
                <span class="font-mono">{{ f.filename }}</span> — {{ f.error }}
              </li>
            </ul>
          </div>
        </div>
      </SectionCard>

      <p class="text-[10px] text-gray-400">
        Changes to storage backends require a server restart to take effect.
      </p>
    </div>
  </template>
</template>
