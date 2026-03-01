<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { getMediaConfig, updateMediaConfig } from '../../api/client'
import type { MediaConfigResponse } from '../../api/types'
import { useSaveState } from '../../composables/useSaveState'
import { useFormSnapshot } from '../../composables/useFormSnapshot'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import FormField from '../../components/ui/FormField.vue'
import SectionCard from '../../components/ui/SectionCard.vue'
import SearchSelect from '../../components/SearchSelect.vue'

const config = ref<MediaConfigResponse | null>(null)

const backend = ref('local')
const endpoint = ref('')
const bucket = ref('')
const region = ref('')
const publicUrl = ref('')
const accessKey = ref('')
const secretKey = ref('')
const pathStyle = ref(false)

const loading = ref(true)
const { saving, saveStatus, error, save } = useSaveState()
const { isDirty: formDirty, takeSnapshot } = useFormSnapshot(() => [
  backend.value, endpoint.value, bucket.value, region.value,
  publicUrl.value, pathStyle.value,
])
const isDirty = computed(() => formDirty.value || accessKey.value !== '' || secretKey.value !== '')

onMounted(async () => {
  try {
    const c = await getMediaConfig()
    config.value = c
    backend.value = c.backend
    endpoint.value = c.endpoint ?? ''
    bucket.value = c.bucket ?? ''
    region.value = c.region ?? ''
    publicUrl.value = c.public_url ?? ''
    pathStyle.value = c.path_style
    takeSnapshot()
  } catch (e: any) {
    error.value = e.message || 'Failed to load media settings'
  } finally {
    loading.value = false
  }
})

const backendOptions = computed(() => [
  { name: 'Local filesystem', slug: 'local' },
  ...(config.value?.s3_available ? [{ name: 'S3-compatible storage', slug: 's3' }] : []),
])

function saveConfig() {
  save(async () => {
    config.value = await updateMediaConfig({
      backend: backend.value,
      endpoint: endpoint.value || undefined,
      bucket: bucket.value || undefined,
      region: region.value || undefined,
      access_key: accessKey.value || undefined,
      secret_key: secretKey.value || undefined,
      public_url: publicUrl.value || undefined,
      path_style: pathStyle.value,
    })
    accessKey.value = ''
    secretKey.value = ''
    takeSnapshot()
  })
}
</script>

<template>
  <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading...</div>

  <template v-else>
    <div class="max-w-xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Storage Backend -->
      <SectionCard title="Storage Backend">
        <div class="space-y-3.5">
          <FormField label="Backend">
            <SearchSelect v-model="backend" :options="backendOptions" placeholder="Select backend..." />
          </FormField>

          <p v-if="!config?.s3_available && backend === 'local'" class="text-[10px] text-gray-400">
            S3 support not compiled in. Rebuild with <code class="font-mono">--features s3</code> to enable it.
          </p>

          <p class="text-[10px] text-gray-400">
            Changing the storage backend requires a server restart to take effect.
          </p>
        </div>
      </SectionCard>

      <!-- S3 Configuration -->
      <SectionCard v-if="backend === 's3'" title="S3 Configuration">
        <div class="space-y-3.5">
          <FormField label="Endpoint" hint="S3-compatible endpoint URL (e.g. https://s3.amazonaws.com, MinIO URL)">
            <input
              v-model="endpoint"
              type="text"
              placeholder="https://s3.amazonaws.com"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Bucket" hint="Name of the S3 bucket for media storage">
            <input
              v-model="bucket"
              type="text"
              placeholder="my-media"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Region" hint="Leave empty to default to us-east-1">
            <input
              v-model="region"
              type="text"
              placeholder="us-east-1"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Public URL" hint="Base URL for accessing uploaded files (e.g. CDN URL)">
            <input
              v-model="publicUrl"
              type="text"
              placeholder="https://cdn.example.com"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Access Key" :hint="config?.has_access_key ? 'A key is already saved. Enter a new one to replace it.' : undefined">
            <input
              v-model="accessKey"
              type="password"
              :placeholder="config?.has_access_key ? '********' : 'AKIA...'"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Secret Key" :hint="config?.has_secret_key ? 'A key is already saved. Enter a new one to replace it.' : undefined">
            <input
              v-model="secretKey"
              type="password"
              :placeholder="config?.has_secret_key ? '********' : 'wJal...'"
              class="input-base font-mono"
            >
          </FormField>

          <label class="flex items-center gap-3 cursor-pointer">
            <input
              v-model="pathStyle"
              type="checkbox"
              class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
            >
            <div>
              <span class="text-sm text-gray-900">Path-style access</span>
              <p class="text-xs text-gray-400 mt-0.5">Required for MinIO and some S3-compatible providers</p>
            </div>
          </label>
        </div>
      </SectionCard>

      <!-- Actions -->
      <div class="flex items-center gap-3">
        <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="saveConfig">
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>
    </div>
  </template>
</template>
