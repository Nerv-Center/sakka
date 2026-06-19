<script setup lang="ts">
import { ref, computed } from 'vue'
import { getMediaConfig, upsertBackendConfig, deleteBackendConfig, migrateMedia, getSettings, updateSettings } from '@/api/client'
import type { MediaConfigResponse, BackendConfigResponse } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { toErrorMessage } from '@/utils/error'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'

const config = ref<MediaConfigResponse | null>(null)
const error = ref('')
const saving = ref(false)

// --- Conversion settings ---
const convertWebp = ref(true)
const convertAvif = ref(false)
const convertJxl = ref(false)
const convertQuality = ref(80)
const videoThumbnails = ref(true)

// --- Video transcoding settings ---
const videoNormalize = ref(true)
const videoOptimize = ref(true)
const videoCrf = ref(23)
const videoAv1 = ref(false)
const videoMaxHeight = ref(0)

const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  convertWebp.value, convertAvif.value, convertJxl.value,
  convertQuality.value, videoThumbnails.value,
  videoNormalize.value, videoOptimize.value, videoCrf.value,
  videoAv1.value, videoMaxHeight.value,
])

async function saveConversion() {
  await updateSettings({
    media_convert_webp: convertWebp.value,
    media_convert_avif: convertAvif.value,
    media_convert_jxl: convertJxl.value,
    media_convert_quality: convertQuality.value,
    media_convert_video_thumbnails: videoThumbnails.value,
    media_convert_video_normalize: videoNormalize.value,
    media_convert_video_optimize: videoOptimize.value,
    media_convert_video_crf: videoCrf.value,
    media_convert_video_av1: videoAv1.value,
    media_convert_video_max_height: videoMaxHeight.value,
  })
  takeSnapshot()
}

async function loadConversionSettings() {
  const settings = await getSettings()
  const rs = settings.runtime_settings
  convertWebp.value = (rs['media.convert.webp'] ?? 'true') === 'true'
  convertAvif.value = rs['media.convert.avif'] === 'true'
  convertJxl.value = rs['media.convert.jxl'] === 'true'
  convertQuality.value = parseInt(rs['media.convert.quality'] ?? '80', 10) || 80
  videoThumbnails.value = (rs['media.convert.video_thumbnails'] ?? 'true') === 'true'
  videoNormalize.value = (rs['media.convert.video.normalize'] ?? 'true') === 'true'
  videoOptimize.value = (rs['media.convert.video.optimize'] ?? 'true') === 'true'
  videoCrf.value = parseInt(rs['media.convert.video.crf'] ?? '23', 10) || 23
  videoAv1.value = rs['media.convert.video.av1'] === 'true'
  videoMaxHeight.value = parseInt(rs['media.convert.video.max_height'] ?? '0', 10) || 0
  takeSnapshot()
}

useSettingsSave(isDirty, saveConversion, loadConversionSettings)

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
  const [c] = await Promise.all([getMediaConfig(), loadConversionSettings()])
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to save backend')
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to remove backend')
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to add backend')
  } finally {
    saving.value = false
  }
}


// --- Migration ---
const migrateSource = ref('')
const migrateDest = ref('')
const migrateDeleteSource = ref(false)
const migrating = ref(false)
const migrateResult = ref<{ migrated: number; failed: { filename: string; error: string }[]; total_bytes?: number } | null>(null)
const dryRunResult = ref<{ migrated: number; total_bytes?: number } | null>(null)

const hasMultipleBackends = computed(() => (config.value?.backends.length ?? 0) >= 2)

const migrateBackendOptions = computed(() =>
  (config.value?.backends ?? []).map(b => ({ name: b.name, slug: b.name }))
)

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`
}

async function runDryRun() {
  if (!migrateSource.value || !migrateDest.value) return
  migrating.value = true
  dryRunResult.value = null
  error.value = ''
  try {
    const result = await migrateMedia(migrateSource.value, migrateDest.value, { dryRun: true })
    dryRunResult.value = result
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Dry run failed')
  } finally {
    migrating.value = false
  }
}

async function runMigration() {
  if (!migrateSource.value || !migrateDest.value) return
  migrating.value = true
  migrateResult.value = null
  dryRunResult.value = null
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

      <!-- Image Conversion -->
      <SectionCard title="Image Conversion">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          Uploaded JPEG and PNG images are automatically converted to modern formats.
          Browsers receive the best format they support via content negotiation.
        </p>

        <div class="space-y-4">
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">WebP</div>
              <div class="text-xs text-admin-muted">Universal support (97%+). Good all-rounder.</div>
            </div>
            <ToggleSwitch v-model="convertWebp" />
          </div>

          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">AVIF</div>
              <div class="text-xs text-admin-muted">Best compression for photos. Requires <span class="font-mono">avifenc</span> CLI.</div>
            </div>
            <ToggleSwitch v-model="convertAvif" />
          </div>

          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">JPEG XL</div>
              <div class="text-xs text-admin-muted">No browser support. Future-proofing only.</div>
            </div>
            <ToggleSwitch v-model="convertJxl" />
          </div>

          <FormField label="Quality" :hint="`${convertQuality}% — higher = larger files, better quality`">
            <RangeSlider v-model="convertQuality" :min="50" :max="100" :step="5" />
          </FormField>
        </div>
      </SectionCard>

      <!-- Video -->
      <SectionCard title="Video Processing">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          Generate poster thumbnails for uploaded videos. Requires <span class="font-mono">ffmpeg</span> on the server.
        </p>
        <div class="flex items-center justify-between">
          <div>
            <div class="text-sm text-admin-fg">Video thumbnails</div>
            <div class="text-xs text-admin-muted">Extract a frame at 1 second as JPEG poster image.</div>
          </div>
          <ToggleSwitch v-model="videoThumbnails" />
        </div>
      </SectionCard>

      <!-- Video Transcoding -->
      <SectionCard title="Video Transcoding">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          Settings for baitai worker video transcoding jobs. Requires <span class="font-mono">ffmpeg</span> on the worker.
        </p>

        <div class="space-y-4">
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">Normalize audio</div>
              <div class="text-xs text-admin-muted">Apply loudness normalization (EBU R128) to transcoded video.</div>
            </div>
            <ToggleSwitch v-model="videoNormalize" />
          </div>

          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">Optimize for streaming</div>
              <div class="text-xs text-admin-muted">Move moov atom to start of file for fast web playback.</div>
            </div>
            <ToggleSwitch v-model="videoOptimize" />
          </div>

          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">AV1 codec (advanced)</div>
              <div class="text-xs text-admin-muted">Use SVT-AV1 instead of H.264. Better compression, slower encoding.</div>
            </div>
            <ToggleSwitch v-model="videoAv1" />
          </div>

          <FormField label="Quality (CRF)" :hint="`CRF ${videoCrf} — lower = better quality, larger file`">
            <RangeSlider
              v-model="videoCrf"
              :min="0"
              :max="videoAv1 ? 63 : 51"
              :step="1"
              :defaultValue="23"
              :snaps="[18, 23, 28]"
            />
          </FormField>

          <FormField label="Max height (px)" hint="Downscale to this height at most. 0 = no downscale.">
            <input
              v-model.number="videoMaxHeight"
              type="number"
              min="0"
              step="1"
              placeholder="0"
              class="input-base font-mono"
            >
          </FormField>
        </div>
      </SectionCard>

      <!-- Backend Cards -->
      <SectionCard
        v-for="b in config.backends"
        :key="b.name"
        :title="b.name"
      >
        <template #actions>
          <span class="text-[10px] px-1.5 py-0.5 rounded bg-admin-surface text-admin-muted uppercase tracking-wide">
            {{ b.type }}
          </span>
          <span
            v-if="b.name === config.default_backend"
            class="text-[10px] px-1.5 py-0.5 rounded bg-admin-accent-soft text-admin-accent uppercase tracking-wide"
          >
            default
          </span>
        </template>

        <div class="space-y-3.5">
          <FormField label="Type">
            <SearchSelect
              v-model="editing[b.name]!.type"
              :options="backendTypeOptions"
              placeholder="Select type..."
            />
          </FormField>

          <template v-if="editing[b.name]!.type === 's3'">
            <FormField label="Endpoint" hint="S3-compatible endpoint URL">
              <input
                v-model="editing[b.name]!.endpoint"
                type="text"
                placeholder="https://s3.amazonaws.com"
                class="input-base font-mono"
              >
            </FormField>

            <FormField label="Bucket">
              <input
                v-model="editing[b.name]!.bucket"
                type="text"
                placeholder="my-media"
                class="input-base font-mono"
              >
            </FormField>

            <FormField label="Region" hint="Leave empty for us-east-1">
              <input
                v-model="editing[b.name]!.region"
                type="text"
                placeholder="us-east-1"
                class="input-base font-mono"
              >
            </FormField>

            <FormField label="Public URL" hint="Base URL for accessing files (e.g. CDN URL)">
              <input
                v-model="editing[b.name]!.publicUrl"
                type="text"
                placeholder="https://cdn.example.com"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              label="Access Key"
              :hint="b.has_access_key ? 'A key is already saved. Enter a new one to replace it.' : undefined"
            >
              <input
                v-model="editing[b.name]!.accessKey"
                type="password"
                :placeholder="b.has_access_key ? '********' : 'AKIA...'"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              label="Secret Key"
              :hint="b.has_secret_key ? 'A key is already saved. Enter a new one to replace it.' : undefined"
            >
              <input
                v-model="editing[b.name]!.secretKey"
                type="password"
                :placeholder="b.has_secret_key ? '********' : 'wJal...'"
                class="input-base font-mono"
              >
            </FormField>

            <label class="flex items-center gap-3 cursor-pointer">
              <input
                v-model="editing[b.name]!.pathStyle"
                type="checkbox"
                class="w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
              >
              <div>
                <span class="text-sm text-admin-fg">Path-style access</span>
                <p class="text-xs text-admin-muted mt-0.5">Required for MinIO and some S3-compatible providers</p>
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
          class="text-xs text-admin-accent hover:text-admin-accent"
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
            <button class="text-xs text-admin-muted hover:text-admin-muted" @click="showNewForm = false">
              Cancel
            </button>
          </div>
        </div>
      </SectionCard>

      <!-- Migration -->
      <SectionCard v-if="hasMultipleBackends" title="Migrate Files">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          Copy all files from one backend to another. Useful when switching storage providers.
        </p>

        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="From">
                <SearchSelect v-model="migrateSource" :options="migrateBackendOptions" placeholder="Source backend" />
              </FormField>
            </div>
            <div class="flex items-center pt-5 text-admin-muted">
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
              class="w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
            >
            <div>
              <span class="text-sm text-admin-fg">Delete from source after transfer</span>
              <p class="text-xs text-admin-muted mt-0.5">Remove files from the source backend once copied successfully.</p>
            </div>
          </label>

          <div class="flex items-center gap-3">
            <button
              class="btn-secondary text-xs"
              :disabled="migrating || !migrateSource || !migrateDest || migrateSource === migrateDest"
              @click="runDryRun"
            >
              Preview
            </button>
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

          <div v-if="dryRunResult" class="text-sm bg-admin-accent-soft border border-admin-accent rounded-lg p-3">
            <strong>{{ dryRunResult.migrated }}</strong> files would be migrated
            <span v-if="dryRunResult.total_bytes">
              ({{ formatBytes(dryRunResult.total_bytes) }} total)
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

      <p class="text-[10px] text-admin-muted">
        Changes to storage backends require a server restart to take effect.
      </p>
    </div>
  </template>
</template>
