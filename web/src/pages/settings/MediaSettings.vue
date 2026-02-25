<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { getMediaConfig, updateMediaConfig } from '../../api/client'
import type { MediaConfigResponse } from '../../api/types'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import FormField from '../../components/ui/FormField.vue'
import SectionCard from '../../components/ui/SectionCard.vue'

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
const saving = ref(false)
const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
const error = ref('')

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
  } catch (e: any) {
    error.value = e.message || 'Failed to load media settings'
  } finally {
    loading.value = false
  }
})

async function saveConfig() {
  saving.value = true
  error.value = ''
  saveStatus.value = 'idle'
  try {
    const result = await updateMediaConfig({
      backend: backend.value,
      endpoint: endpoint.value || undefined,
      bucket: bucket.value || undefined,
      region: region.value || undefined,
      access_key: accessKey.value || undefined,
      secret_key: secretKey.value || undefined,
      public_url: publicUrl.value || undefined,
      path_style: pathStyle.value,
    })
    config.value = result
    accessKey.value = ''
    secretKey.value = ''
    saveStatus.value = 'saved'
    setTimeout(() => { saveStatus.value = 'idle' }, 3000)
  } catch (e: any) {
    error.value = e.message || 'Save failed'
    saveStatus.value = 'error'
  } finally {
    saving.value = false
  }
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
            <select v-model="backend" class="input-base">
              <option value="local">Local filesystem</option>
              <option v-if="config?.s3_available" value="s3">S3-compatible storage</option>
            </select>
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
        <button
          class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50"
          :disabled="saving || loading"
          @click="saveConfig"
        >
          {{ saving ? 'Saving...' : 'Save' }}
        </button>

        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>
    </div>
  </template>
</template>
