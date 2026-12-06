<script setup lang="ts">
import { ref, computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { getMediaConfig, getUploadUsage, upsertBackendConfig, deleteBackendConfig, migrateMedia } from '@/api/media'
import { getInstanceSettings } from '@/api/client'
import type { MediaConfigResponse, UploadUsage } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import Badge from '@/components/ui/Badge.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EncodingDefaults from '@/components/encoding/EncodingDefaults.vue'
import ByteSizeInput from '@/components/ui/ByteSizeInput.vue'
import { formatSize } from '@/components/media/media-file'
import { MIN_ALLOWANCE_BYTES } from '@/components/media/upload-usage'

const { t } = useI18n()

const config = ref<MediaConfigResponse | null>(null)
const uploadUsage = ref<UploadUsage | null>(null)

/** The engine keeps 2 GiB free when the floor setting was never saved. */
const FREE_SPACE_FLOOR_DEFAULT = 2 * 1073741824
/** Upload limits are stored in bytes; 0 means no limit. */
const UPLOAD_LIMIT_KEYS = ['media.upload.site_cap_bytes', 'media.upload.free_space_floor_bytes', 'media.upload.default_allowance_bytes'] as const

const DEFAULT_ALLOWANCE_KEY = 'media.upload.default_allowance_bytes'
/** The typed default allowance is above 0 and below the minimum; nothing was saved for it. */
const allowanceTooSmall = ref(false)
const allowanceErrorId = useId()

/** Saves a typed limit, except a default allowance below the minimum. An emptied input saves 0. */
function commitUploadLimit(key: typeof UPLOAD_LIMIT_KEYS[number], bytes: number | null, commit: (next: unknown) => unknown) {
  if (key === DEFAULT_ALLOWANCE_KEY) {
    allowanceTooSmall.value = bytes !== null && bytes > 0 && bytes < MIN_ALLOWANCE_BYTES
    if (allowanceTooSmall.value) return
  }
  commit(bytes ?? 0)
}

/** A saved value, Undo included, replaces whatever was typed, so a refusal of the typed value no longer applies. */
function onUploadLimitCommitted(key: typeof UPLOAD_LIMIT_KEYS[number]) {
  if (key === DEFAULT_ALLOWANCE_KEY) allowanceTooSmall.value = false
}

function uploadLimitValue(key: typeof UPLOAD_LIMIT_KEYS[number]): unknown {
  const v = values.value[key]
  return v === undefined && key === 'media.upload.free_space_floor_bytes' ? FREE_SPACE_FLOOR_DEFAULT : v
}
const error = ref('')
const saving = ref(false)

const values = ref<Record<string, unknown>>({})
const qualityDraft = ref<number | null>(null)
const crfDraft = ref<number | null>(null)
const videoAv1 = ref(false)
const encodingDefaults = ref<Record<string, number>>({})

function onEncodingDefaultsChanged(defaults: Record<string, number>) {
  encodingDefaults.value = defaults
}

async function loadConversionSettings() {
  const scope = await getInstanceSettings()
  values.value = (scope.values ?? {}) as Record<string, unknown>
  videoAv1.value = values.value['media.convert.video.av1'] === true
}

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
  // The site upload total is an extra figure: without it the page still
  // loads, and the line under the cap does not show.
  const [c, usage] = await Promise.all([getMediaConfig(), getUploadUsage().catch(() => null), loadConversionSettings()])
  config.value = c
  uploadUsage.value = usage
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

/** Backends whose saved definition waits for a server restart. */
const restartPending = computed(() => new Set(config.value?.restart_required ?? []))
/** Removed backends the running server still uses until it restarts. */
const removedBackends = computed(() => (config.value?.restart_required ?? [])
  .filter(name => !config.value?.backends.some(b => b.name === name)))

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
    error.value = toErrorMessage(e, 'Could not save backend. Try again.')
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
      error.value = toErrorMessage(e, 'Could not remove backend. Try again.')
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
    error.value = toErrorMessage(e, 'Could not add backend. Try again.')
  } finally {
    saving.value = false
  }
}


// --- Migration ---
const migrateSource = ref('')
const migrateDest = ref('')
const migrateDeleteSource = ref(false)
const migrating = ref(false)
const migrateResult = ref<{ migrated: number; failed: { filename: string; error: string }[]; total_bytes?: number | null } | null>(null)
const dryRunResult = ref<{ migrated: number; total_bytes?: number | null } | null>(null)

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

  <div v-else-if="!config && error" class="max-w-3xl">
    <ErrorBanner :message="error" :dismissible="false" />
  </div>

  <template v-else-if="config">
    <div class="max-w-3xl space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <EncodingDefaults @defaults-changed="onEncodingDefaultsChanged" />

      <!-- Image Conversion -->
      <SectionCard :title="t('settings.mediaSettings.imageConversion.title')">
        <SettingRow key-name="media.convert.webp" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.webp']" />
        <SettingRow key-name="media.convert.avif" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.avif']" />
        <SettingRow key-name="media.convert.jxl" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.jxl']" />
        <SettingRow
          key-name="media.convert.quality"
          :scope="INSTANCE_SCOPE"
          :initial-value="values['media.convert.quality']"
          :label="encodingDefaults.avif == null ? undefined : 'WebP quality'"
          :description="encodingDefaults.avif == null ? undefined : 'AVIF uses the selected encoding preset.'"
          commit-mode="atomic"
          multiline
        >
          <template #default="{ value, commit, disabled, controlAttrs }">
            <RangeSlider :model-value="qualityDraft ?? Number(value ?? 80)" :min="50" :max="100" :step="5" unit="%" :disabled="disabled" class="w-full" v-bind="controlAttrs" @update:model-value="qualityDraft = $event" @change="commit($event); qualityDraft = null" />
          </template>
        </SettingRow>
      </SectionCard>

      <!-- Video -->
      <SectionCard :title="t('settings.mediaSettings.videoProcessing.title')" :description="t('settings.mediaSettings.videoProcessing.hint')">
        <SettingRow key-name="media.convert.video_thumbnails" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.video_thumbnails']" />
      </SectionCard>

      <!-- Video Transcoding -->
      <SectionCard :title="t('settings.mediaSettings.videoTranscoding.title')" :description="t('settings.mediaSettings.videoTranscoding.hint')">
        <template v-if="encodingDefaults.video == null">
          <SettingRow key-name="media.convert.video.normalize" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.video.normalize']" />
          <SettingRow key-name="media.convert.video.optimize" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.video.optimize']" />
          <SettingRow key-name="media.convert.video.av1" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.video.av1']" @committed="videoAv1 = $event === true" />
          <SettingRow key-name="media.convert.video.crf" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.video.crf']" commit-mode="atomic" multiline>
            <template #default="{ value, commit, disabled, controlAttrs }">
              <RangeSlider :model-value="crfDraft ?? Number(value ?? 23)" :min="0" :max="videoAv1 ? 63 : 51" :step="1" :default-value="23" :snaps="[18, 23, 28]" :disabled="disabled" class="w-full" v-bind="controlAttrs" @update:model-value="crfDraft = $event" @change="commit($event); crfDraft = null" />
            </template>
          </SettingRow>
          <SettingRow key-name="media.convert.video.max_height" :scope="INSTANCE_SCOPE" :initial-value="values['media.convert.video.max_height']" :numeric-min="0" :numeric-max="4320" :numeric-step="120" />
        </template>
        <p v-else class="px-4 py-3 text-xs text-admin-muted">The selected video preset supplies these values for future uploads.</p>
      </SectionCard>

      <!-- Backend Cards -->
      <SectionCard
        v-for="b in config.backends"
        :key="b.name"
        :title="b.name"
        :data-backend="b.name"
      >
        <template v-if="restartPending.has(b.name)" #titleSuffix>
          <Badge variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
        </template>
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

        <div>
          <FormField layout="row" :label="t('settings.mediaSettings.backends.typeLabel')">
            <SearchSelect
              v-model="editing[b.name]!.type"
              :options="backendTypeOptions"
              :placeholder="t('settings.mediaSettings.backends.selectType')"
            />
          </FormField>

          <template v-if="editing[b.name]!.type === 's3'">
            <FormField layout="row" :label="t('settings.mediaSettings.backends.endpointLabel')">
              <input
                v-model="editing[b.name]!.endpoint"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.endpointPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField layout="row" :label="t('settings.mediaSettings.backends.bucketLabel')">
              <input
                v-model="editing[b.name]!.bucket"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.bucketPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField layout="row" :label="t('settings.mediaSettings.backends.regionLabel')" :hint="t('settings.mediaSettings.backends.regionHint')">
              <input
                v-model="editing[b.name]!.region"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.regionPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField layout="row" :label="t('settings.mediaSettings.backends.publicUrlLabel')">
              <input
                v-model="editing[b.name]!.publicUrl"
                type="text"
                :placeholder="t('settings.mediaSettings.backends.publicUrlPlaceholder')"
                class="input-base font-mono"
              >
            </FormField>

            <FormField
              layout="row"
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
              layout="row"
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

            <div class="flex items-center justify-between gap-4 border-t border-admin-border py-3">
              <div>
                <span class="text-[13.5px] text-admin-fg">{{ t('settings.mediaSettings.backends.pathStyleLabel') }}</span>
                <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.mediaSettings.backends.pathStyleHint') }}</p>
              </div>
              <ToggleSwitch
                :model-value="editing[b.name]!.pathStyle"
                :aria-label="t('settings.mediaSettings.backends.pathStyleLabel')"
                @update:model-value="editing[b.name]!.pathStyle = $event"
              />
            </div>
          </template>

          <div class="flex justify-end gap-2 pt-3 border-t border-admin-border">
            <button
              v-if="config.backends.length > 1"
              class="btn-danger text-xs"
              :disabled="saving"
              @click="askRemoveBackend(b.name)"
            >
              {{ t('settings.mediaSettings.backends.remove') }}
            </button>
            <button
              class="btn-primary text-xs"
              :disabled="saving"
              @click="saveBackend(b.name)"
            >
              {{ t('settings.mediaSettings.backends.save') }}
            </button>
          </div>
        </div>
      </SectionCard>

      <SectionCard v-for="name in removedBackends" :key="`removed-${name}`" :data-backend-removed="name">
        <template #header>
          <h2 class="text-sm font-medium text-admin-muted break-words">
            {{ name }}
            <span class="ml-1.5 inline-flex align-middle gap-1.5">
              <Badge variant="gray" size="xs">{{ t('settings.mediaSettings.backends.removedLabel') }}</Badge>
              <Badge variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
            </span>
          </h2>
        </template>
      </SectionCard>

      <!-- Add Backend -->
      <div v-if="!showNewForm">
        <button
          class="text-xs text-admin-accent hover:text-admin-accent"
          @click="showNewForm = true"
        >
          <span class="i-carbon-add" aria-hidden="true" />
          {{ t('settings.mediaSettings.backends.addBackend') }}
        </button>
      </div>
      <SectionCard v-else :title="t('settings.mediaSettings.backends.newBackendTitle')">
        <div>
          <FormField layout="row" :label="t('settings.mediaSettings.backends.nameLabel')" :hint="t('settings.mediaSettings.backends.nameHint')">
            <input
              v-model="newName"
              type="text"
              :placeholder="t('settings.mediaSettings.backends.namePlaceholder')"
              class="input-base font-mono"
            >
          </FormField>
          <FormField layout="row" :label="t('settings.mediaSettings.backends.typeLabel')">
            <SearchSelect v-model="newType" :options="backendTypeOptions" :placeholder="t('settings.mediaSettings.backends.selectType')" />
          </FormField>
          <div class="flex justify-end gap-2 pt-3 border-t border-admin-border">
            <button class="text-xs text-admin-muted hover:text-admin-muted" @click="showNewForm = false">
              {{ t('settings.mediaSettings.backends.cancel') }}
            </button>
            <button class="btn-primary text-xs" :disabled="saving || !newName.trim()" @click="addBackend">
              {{ t('settings.mediaSettings.backends.add') }}
            </button>
          </div>
        </div>
      </SectionCard>

      <!-- Upload limits -->
      <SectionCard :title="t('settings.mediaSettings.uploadLimits.title')">
        <SettingRow
          v-for="key in UPLOAD_LIMIT_KEYS"
          :key="key"
          :key-name="key"
          :scope="INSTANCE_SCOPE"
          :initial-value="uploadLimitValue(key)"
          undoable
          @committed="onUploadLimitCommitted(key)"
        >
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div class="flex flex-col items-end gap-1">
              <ByteSizeInput
                :model-value="typeof value === 'number' ? value : null"
                :min="key === DEFAULT_ALLOWANCE_KEY ? MIN_ALLOWANCE_BYTES : 0"
                :placeholder="t('settings.mediaSettings.uploadLimits.noLimit')"
                :disabled="disabled"
                :invalid="controlAttrs['aria-invalid'] === 'true' || (key === DEFAULT_ALLOWANCE_KEY && allowanceTooSmall)"
                :aria-label="controlAttrs['aria-label']"
                :aria-describedby="key === DEFAULT_ALLOWANCE_KEY && allowanceTooSmall ? `${controlAttrs['aria-describedby']} ${allowanceErrorId}` : controlAttrs['aria-describedby']"
                :aria-busy="controlAttrs['aria-busy']"
                @update:model-value="commitUploadLimit(key, $event, commit)"
              />
              <p v-if="key === DEFAULT_ALLOWANCE_KEY && allowanceTooSmall" :id="allowanceErrorId" role="alert" class="m-0 text-xs text-admin-danger">
                {{ t('pages.usersPage.allowanceDialog.minimum') }}
              </p>
              <p v-if="key === 'media.upload.site_cap_bytes' && uploadUsage?.site_used_bytes != null" class="text-xs text-admin-muted">
                {{ t('settings.mediaSettings.uploadLimits.uploadsNow', { size: formatSize(uploadUsage.site_used_bytes) }) }}
              </p>
            </div>
          </template>
        </SettingRow>
      </SectionCard>

      <!-- Migration -->
      <SectionCard v-if="hasMultipleBackends" :title="t('settings.mediaSettings.migration.title')">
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
            <span class="text-sm text-admin-fg">{{ t('settings.mediaSettings.migration.deleteSourceLabel') }}</span>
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
              {{ migrateResult.migrated }} {{ migrateResult.migrated === 1 ? t('settings.mediaSettings.migration.file') : t('settings.mediaSettings.migration.files') }} {{ t('settings.mediaSettings.migration.migrated') }}<template v-if="migrateResult.failed.length">, {{ migrateResult.failed.length }} {{ t('settings.mediaSettings.migration.failed') }}</template>
            </p>
            <ul v-if="migrateResult.failed.length" class="mt-2 space-y-1">
              <li v-for="f in migrateResult.failed" :key="f.filename" class="text-xs text-amber-700">
                <span class="font-mono">{{ f.filename }}</span> — {{ f.error }}
              </li>
            </ul>
          </div>
        </div>
      </SectionCard>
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
