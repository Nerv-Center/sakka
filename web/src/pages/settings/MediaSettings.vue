<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getMediaConfig, upsertBackendConfig, deleteBackendConfig, migrateMedia, getSettings, updateSettings } from '@/api/client'
import type { MediaConfigResponse } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { toErrorMessage } from '@/utils/error'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'

const { t } = useI18n()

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
  { name: t('settings.mediaSettings.backends.typeLocal'), slug: 'local' },
  ...(config.value?.s3_available ? [{ name: t('settings.mediaSettings.backends.typeS3'), slug: 's3' }] : []),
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

const removeBackendAction = useConfirmAction<string>()

function askRemoveBackend(name: string) {
  removeBackendAction.request(name)
}

async function executeRemoveBackend() {
  await removeBackendAction.execute(async (name) => {
    saving.value = true
    try {
      config.value = await deleteBackendConfig({ name })
      delete editing.value[name]
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Failed to remove backend')
      throw e
    } finally {
      saving.value = false
    }
  })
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
  <LoadingPlaceholder v-if="loading" :text="t('settings.mediaSettings.loadingSettings')" />

  <template v-else-if="config">
    <div class="max-w-xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Image Conversion -->
      <SectionCard :title="t('settings.mediaSettings.imageConversion.title')">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          {{ t('settings.mediaSettings.imageConversion.hint') }}
        </p>

        <div class="space-y-4">
          <div class="flex items-center justify-between" data-setting-id="media-webp">
            <div>
              <div class="text-sm text-admin-fg">WebP</div>
              <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.imageConversion.webpHint') }}</div>
            </div>
            <ToggleSwitch v-model="convertWebp" aria-label="WebP" />
          </div>

          <div class="flex items-center justify-between" data-setting-id="media-avif">
            <div>
              <div class="text-sm text-admin-fg">AVIF</div>
              <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.imageConversion.avifHint') }}</div>
            </div>
            <ToggleSwitch v-model="convertAvif" aria-label="AVIF" />
          </div>

          <div class="flex items-center justify-between" data-setting-id="media-jxl">
            <div>
              <div class="text-sm text-admin-fg">JPEG XL</div>
              <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.imageConversion.jxlHint') }}</div>
            </div>
            <ToggleSwitch v-model="convertJxl" aria-label="JPEG XL" />
          </div>

          <FormField data-setting-id="media-quality" :label="t('settings.mediaSettings.imageConversion.qualityLabel')" :hint="`${convertQuality}% — ${t('settings.mediaSettings.imageConversion.qualityHint')}`">
            <RangeSlider v-model="convertQuality" :min="50" :max="100" :step="5" />
          </FormField>
        </div>
      </SectionCard>

      <!-- Video -->
      <SectionCard :title="t('settings.mediaSettings.videoProcessing.title')">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          {{ t('settings.mediaSettings.videoProcessing.hint') }}
        </p>
        <div class="flex items-center justify-between" data-setting-id="video-thumbnails">
          <div>
            <div class="text-sm text-admin-fg">{{ t('settings.mediaSettings.videoProcessing.thumbnailsLabel') }}</div>
            <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.videoProcessing.thumbnailsHint') }}</div>
          </div>
          <ToggleSwitch v-model="videoThumbnails" :aria-label="t('settings.mediaSettings.videoProcessing.thumbnailsLabel')" />
        </div>
      </SectionCard>

      <!-- Video Transcoding -->
      <SectionCard :title="t('settings.mediaSettings.videoTranscoding.title')">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          {{ t('settings.mediaSettings.videoTranscoding.hint') }}
        </p>

        <div class="space-y-4">
          <div class="flex items-center justify-between" data-setting-id="video-normalize">
            <div>
              <div class="text-sm text-admin-fg">{{ t('settings.mediaSettings.videoTranscoding.normalizeLabel') }}</div>
              <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.videoTranscoding.normalizeHint') }}</div>
            </div>
            <ToggleSwitch v-model="videoNormalize" :aria-label="t('settings.mediaSettings.videoTranscoding.normalizeLabel')" />
          </div>

          <div class="flex items-center justify-between" data-setting-id="video-optimize">
            <div>
              <div class="text-sm text-admin-fg">{{ t('settings.mediaSettings.videoTranscoding.optimizeLabel') }}</div>
              <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.videoTranscoding.optimizeHint') }}</div>
            </div>
            <ToggleSwitch v-model="videoOptimize" :aria-label="t('settings.mediaSettings.videoTranscoding.optimizeLabel')" />
          </div>

          <div class="flex items-center justify-between" data-setting-id="video-av1">
            <div>
              <div class="text-sm text-admin-fg">{{ t('settings.mediaSettings.videoTranscoding.av1Label') }}</div>
              <div class="text-xs text-admin-muted">{{ t('settings.mediaSettings.videoTranscoding.av1Hint') }}</div>
            </div>
            <ToggleSwitch v-model="videoAv1" :aria-label="t('settings.mediaSettings.videoTranscoding.av1Label')" />
          </div>

          <FormField data-setting-id="video-crf" :label="t('settings.mediaSettings.videoTranscoding.crfLabel')" :hint="`CRF ${videoCrf} — ${t('settings.mediaSettings.videoTranscoding.crfHint')}`">
            <RangeSlider
              v-model="videoCrf"
              :min="0"
              :max="videoAv1 ? 63 : 51"
              :step="1"
              :defaultValue="23"
              :snaps="[18, 23, 28]"
            />
          </FormField>

          <FormField data-setting-id="video-max-height" :label="t('settings.mediaSettings.videoTranscoding.maxHeightLabel')" :hint="t('settings.mediaSettings.videoTranscoding.maxHeightHint')">
            <!-- 0 = no downscale, matching the old placeholder="0" hint semantics -->
            <NumberStepper
              :model-value="videoMaxHeight"
              :min="0"
              :max="4320"
              :placeholder="0"
              @update:model-value="videoMaxHeight = $event ?? 0"
            />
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
            {{ t('settings.mediaSettings.backends.defaultLabel') }}
          </span>
        </template>

        <div class="space-y-3.5">
          <FormField :label="t('settings.mediaSettings.backends.typeLabel')">
            <SearchSelect
              v-model="editing[b.name]!.type"
              :options="backendTypeOptions"
              :placeholder="t('settings.mediaSettings.backends.selectType')"
            />
          </FormField>

          <template v-if="editing[b.name]!.type === 's3'">
            <FormField :label="t('settings.mediaSettings.backends.endpointLabel')" :hint="t('settings.mediaSettings.backends.endpointHint')">
              <input
                v-model="editing[b.name]!.endpoint"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.endpointPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField :label="t('settings.mediaSettings.backends.bucketLabel')">
              <input
                v-model="editing[b.name]!.bucket"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.bucketPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField :label="t('settings.mediaSettings.backends.regionLabel')" :hint="t('settings.mediaSettings.backends.regionHint')">
              <input
                v-model="editing[b.name]!.region"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.regionPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField :label="t('settings.mediaSettings.backends.publicUrlLabel')" :hint="t('settings.mediaSettings.backends.publicUrlHint')">
              <input
                v-model="editing[b.name]!.publicUrl"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.publicUrlPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              :label="t('settings.mediaSettings.backends.accessKeyLabel')"
              :hint="b.has_access_key ? t('settings.mediaSettings.backends.keyReplaceHint') : undefined"
            >
              <input
                v-model="editing[b.name]!.accessKey"
                type="password"
                :placeholder="b.has_access_key ? '********' : 'AKIA...'"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              :label="t('settings.mediaSettings.backends.secretKeyLabel')"
              :hint="b.has_secret_key ? t('settings.mediaSettings.backends.keyReplaceHint') : undefined"
            >
              <input
                v-model="editing[b.name]!.secretKey"
                type="password"
                :placeholder="b.has_secret_key ? '********' : 'wJal...'"
                class="input-base font-mono"
              >
            </FormField>

            <div class="flex items-center justify-between">
              <div>
                <span class="text-sm text-admin-fg">{{ t('settings.mediaSettings.backends.pathStyleLabel') }}</span>
                <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.mediaSettings.backends.pathStyleHint') }}</p>
              </div>
              <ToggleSwitch
                :model-value="editing[b.name]!.pathStyle"
                :aria-label="t('settings.mediaSettings.backends.pathStyleLabel')"
                @update:model-value="editing[b.name]!.pathStyle = $event"
              />
            </div>
          </template>

          <div class="flex gap-2 pt-1">
            <button
              class="btn-primary text-xs"
              :disabled="saving"
              @click="saveBackend(b.name)"
            >
              {{ t('settings.mediaSettings.backends.save') }}
            </button>
            <button
              v-if="config.backends.length > 1"
              class="btn-danger text-xs"
              :disabled="saving"
              @click="askRemoveBackend(b.name)"
            >
              {{ t('settings.mediaSettings.backends.remove') }}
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
          {{ t('settings.mediaSettings.backends.addBackend') }}
        </button>
      </div>
      <SectionCard v-else :title="t('settings.mediaSettings.backends.newBackendTitle')">
        <div class="space-y-3.5">
          <FormField :label="t('settings.mediaSettings.backends.nameLabel')" :hint="t('settings.mediaSettings.backends.nameHint')">
            <input
              v-model="newName"
              type="text"
              :placeholder="t('settings.mediaSettings.backends.namePlaceholder')"
              class="input-base font-mono"
            >
          </FormField>
          <FormField :label="t('settings.mediaSettings.backends.typeLabel')">
            <SearchSelect v-model="newType" :options="backendTypeOptions" :placeholder="t('settings.mediaSettings.backends.selectType')" />
          </FormField>
          <div class="flex gap-2 pt-1">
            <button class="btn-primary text-xs" :disabled="saving || !newName.trim()" @click="addBackend">
              {{ t('settings.mediaSettings.backends.add') }}
            </button>
            <button class="text-xs text-admin-muted hover:text-admin-muted" @click="showNewForm = false">
              {{ t('settings.mediaSettings.backends.cancel') }}
            </button>
          </div>
        </div>
      </SectionCard>

      <!-- Migration -->
      <SectionCard v-if="hasMultipleBackends" :title="t('settings.mediaSettings.migration.title')">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          {{ t('settings.mediaSettings.migration.hint') }}
        </p>

        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="flex-1">
              <FormField :label="t('settings.mediaSettings.migration.fromLabel')">
                <SearchSelect v-model="migrateSource" :options="migrateBackendOptions" :placeholder="t('settings.mediaSettings.migration.sourcePlaceholder')" />
              </FormField>
            </div>
            <div class="flex items-center pt-5 text-admin-muted">
              <div class="i-carbon-arrow-right text-lg" />
            </div>
            <div class="flex-1">
              <FormField :label="t('settings.mediaSettings.migration.toLabel')">
                <SearchSelect v-model="migrateDest" :options="migrateBackendOptions" :placeholder="t('settings.mediaSettings.migration.destPlaceholder')" />
              </FormField>
            </div>
          </div>

          <div class="flex items-center justify-between">
            <div>
              <span class="text-sm text-admin-fg">{{ t('settings.mediaSettings.migration.deleteSourceLabel') }}</span>
              <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.mediaSettings.migration.deleteSourceHint') }}</p>
            </div>
            <ToggleSwitch v-model="migrateDeleteSource" :aria-label="t('settings.mediaSettings.migration.deleteSourceLabel')" />
          </div>

          <div class="flex items-center gap-3">
            <button
              class="btn-secondary text-xs"
              :disabled="migrating || !migrateSource || !migrateDest || migrateSource === migrateDest"
              @click="runDryRun"
            >
              {{ t('settings.mediaSettings.migration.preview') }}
            </button>
            <button
              class="btn-primary text-xs"
              :disabled="migrating || !migrateSource || !migrateDest || migrateSource === migrateDest"
              @click="runMigration"
            >
              {{ migrating ? t('settings.mediaSettings.migration.migrating') : t('settings.mediaSettings.migration.migrate') }}
            </button>
            <span v-if="migrateSource === migrateDest && migrateSource" class="text-xs text-orange-400">
              {{ t('settings.mediaSettings.migration.sameSrcDest') }}
            </span>
          </div>

          <div v-if="dryRunResult" class="text-sm bg-admin-accent-soft border border-admin-accent rounded-lg p-3">
            <strong>{{ dryRunResult.migrated }}</strong> {{ t('settings.mediaSettings.migration.dryRunResult') }}
            <span v-if="dryRunResult.total_bytes">
              ({{ formatBytes(dryRunResult.total_bytes) }} {{ t('settings.mediaSettings.migration.total') }})
            </span>
          </div>

          <!-- Result -->
          <div v-if="migrateResult" class="rounded-lg p-3 text-sm" :class="migrateResult.failed.length ? 'bg-amber-50 border border-amber-200' : 'bg-green-50 border border-green-200'">
            <p :class="migrateResult.failed.length ? 'text-amber-800' : 'text-green-800'">
              {{ migrateResult.migrated }} {{ migrateResult.migrated === 1 ? t('settings.mediaSettings.migration.file') : t('settings.mediaSettings.migration.files') }} {{ t('settings.mediaSettings.migration.migrated') }}
              <template v-if="migrateResult.failed.length">
                · {{ migrateResult.failed.length }} {{ t('settings.mediaSettings.migration.failed') }}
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
        {{ t('settings.mediaSettings.backends.restartNote') }}
      </p>
    </div>

    <ConfirmModal
      v-if="removeBackendAction.pending.value"
      :title="t('settings.mediaSettings.backends.removeConfirmTitle')"
      :message="t('settings.mediaSettings.backends.removeConfirm', { name: removeBackendAction.pending.value })"
      :confirm-label="t('settings.mediaSettings.backends.remove')"
      :loading="removeBackendAction.loading.value"
      variant="danger"
      @confirm="executeRemoveBackend"
      @cancel="removeBackendAction.cancel"
    />
  </template>
</template>
