<script setup lang="ts">
import { ref, computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { getMediaConfig, getUploadUsage, upsertBackendConfig, deleteBackendConfig, migrateMedia, setDefaultUploadBackend } from '@/api/media'
import { getInstanceSettings } from '@/api/client'
import type { BackendConfigResponse, MediaConfigResponse, UploadUsage } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import S3BackendFields from '@/components/settings/S3BackendFields.vue'
import { emptyS3Fields, missingS3Fields, type S3Fields, type S3RequiredField } from '@/components/settings/s3BackendFields'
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
const savingDefault = ref<string | null>(null)
const migrating = ref(false)
const backendBusy = computed(() => saving.value || migrating.value)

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
type BackendEdit = S3Fields & { type: string }
const editing = ref<Record<string, BackendEdit>>({})
/** Per backend, the required S3 settings its last Save found blank. */
const missing = ref<Record<string, S3RequiredField[]>>({})

function editState(b: BackendConfigResponse): BackendEdit {
  return {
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

function isBackendDirty(b: BackendConfigResponse): boolean {
  const draft = editing.value[b.name]
  if (!draft) return false
  const saved = editState(b)
  return (Object.keys(saved) as (keyof BackendEdit)[]).some(key => draft[key] !== saved[key])
}

function applyBackendConfig(next: MediaConfigResponse, savedName?: string) {
  const previous = new Map(config.value?.backends.map(backend => [backend.name, backend]))
  editing.value = Object.fromEntries(next.backends.map(b => {
    const stored = previous.get(b.name)
    const draft = b.name !== savedName && stored && isBackendDirty(stored) ? editing.value[b.name] : undefined
    return [b.name, draft ?? editState(b)]
  }))
  config.value = next
}

function canMakeDefault(backend: BackendConfigResponse): boolean {
  return backend.name !== config.value?.selected_upload_backend
    && backend.upload_available && !isBackendDirty(backend)
}

async function makeDefault(backend: BackendConfigResponse) {
  if (backendBusy.value || !canMakeDefault(backend)) return
  saving.value = true
  savingDefault.value = backend.name
  error.value = ''
  try {
    applyBackendConfig(await setDefaultUploadBackend(backend.name))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('settings.mediaSettings.backends.setDefaultFailed'))
  } finally {
    savingDefault.value = null
    saving.value = false
  }
}

const pendingDefault = ref<BackendConfigResponse | null>(null)

function askMakeDefault(backend: BackendConfigResponse) {
  if (backendBusy.value || !canMakeDefault(backend)) return
  if (backend.type === 's3') pendingDefault.value = backend
  else void makeDefault(backend)
}

function confirmMakeDefault() {
  const backend = pendingDefault.value
  pendingDefault.value = null
  if (backend) void makeDefault(backend)
}

// New backend form
const showNewForm = ref(false)
const newName = ref('')
const newType = ref('s3')
const newFields = ref<S3Fields>(emptyS3Fields())
const newMissing = ref<S3RequiredField[]>([])
const canAddBackend = computed(() => {
  const name = newName.value.trim()
  return !!name && !config.value?.backends.some(backend => backend.name === name)
})

function openNewForm() {
  newName.value = ''
  newType.value = config.value?.s3_available ? 's3' : 'local'
  newFields.value = emptyS3Fields()
  newMissing.value = []
  showNewForm.value = true
}

async function loadConfig() {
  // The site upload total is an extra figure: without it the page still
  // loads, and the line under the cap does not show.
  const [c, usage] = await Promise.all([getMediaConfig(), getUploadUsage().catch(() => null), loadConversionSettings()])
  config.value = c
  uploadUsage.value = usage
  editing.value = Object.fromEntries(c.backends.map(b => [b.name, editState(b)]))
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
  if (backendBusy.value) return
  const ed = editing.value[name]
  if (!ed) return
  const stored = config.value?.backends.find(b => b.name === name)
  missing.value[name] = ed.type === 's3'
    ? missingS3Fields(ed, { hasAccessKey: stored?.has_access_key ?? false, hasSecretKey: stored?.has_secret_key ?? false })
    : []
  if (missing.value[name].length) return
  saving.value = true
  error.value = ''
  try {
    // An empty text field is sent as "" and clears the stored value. The key
    // inputs never show the stored keys, so a blank key is left out and the
    // server keeps the stored one.
    applyBackendConfig(await upsertBackendConfig({
      name,
      type: ed.type,
      endpoint: ed.endpoint,
      bucket: ed.bucket,
      region: ed.region,
      access_key: ed.accessKey || undefined,
      secret_key: ed.secretKey || undefined,
      public_url: ed.publicUrl,
      path_style: ed.pathStyle,
    }), name)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not save backend. Try again.')
  } finally {
    saving.value = false
  }
}

const removeBackendAction = useConfirmAction<string>()

function storageTypeLabel(name: string): string {
  const s3 = config.value?.backends.some(b => b.name === name && b.type === 's3')
  return t(s3 ? 'settings.mediaSettings.backends.s3Label' : 'settings.mediaSettings.backends.localLabel')
}

function askRemoveBackend(name: string) {
  if (backendBusy.value || name === config.value?.selected_upload_backend) return
  removeBackendAction.request(name)
}

async function executeRemoveBackend() {
  if (backendBusy.value) return
  await removeBackendAction.execute(async (name) => {
    saving.value = true
    error.value = ''
    try {
      applyBackendConfig(await deleteBackendConfig({ name }))
      delete missing.value[name]
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Could not remove backend. Try again.')
    } finally {
      saving.value = false
    }
  })
}

async function addBackend() {
  if (backendBusy.value || !canAddBackend.value) return
  const name = newName.value.trim()
  // An S3 backend is saved with every setting it needs to start, in one request.
  const s3 = newType.value === 's3'
  newMissing.value = s3 ? missingS3Fields(newFields.value, { hasAccessKey: false, hasSecretKey: false }) : []
  if (newMissing.value.length) return
  saving.value = true
  error.value = ''
  try {
    const f = newFields.value
    applyBackendConfig(await upsertBackendConfig(s3
      ? {
          name, type: 's3', endpoint: f.endpoint, bucket: f.bucket, region: f.region,
          public_url: f.publicUrl, access_key: f.accessKey, secret_key: f.secretKey, path_style: f.pathStyle,
        }
      : { name, type: newType.value }), name)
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
const migrateResult = ref<{ migrated: number; failed: { filename: string; error: string }[]; total_bytes?: number | null } | null>(null)
const dryRunResult = ref<{ migrated: number; total_bytes?: number | null } | null>(null)

const hasMultipleBackends = computed(() => (config.value?.backends.length ?? 0) >= 2)

// A backend added since startup has no running backend to move files to or
// from until the server restarts.
const migrateBackendOptions = computed(() =>
  (config.value?.backends ?? []).map(b => ({
    name: b.type === 's3' ? t('settings.mediaSettings.migration.s3Name', { name: b.name }) : b.name,
    slug: b.name,
    notLoaded: !b.loaded,
  }))
)
const migratesToS3 = computed(() =>
  config.value?.backends.some(b => b.name === migrateDest.value && b.type === 's3') ?? false)

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`
}

async function runDryRun() {
  if (backendBusy.value || !migrateSource.value || !migrateDest.value) return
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
  if (backendBusy.value || !migrateSource.value || !migrateDest.value) return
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
      <ErrorBanner
        v-if="config.upload_default === null"
        :message="t('settings.mediaSettings.backends.defaultUnavailable')"
        :dismissible="false"
      />
      <SectionCard
        v-for="b in config.backends"
        :key="b.name"
        :title="b.name"
        :subtitle="isBackendDirty(b) ? t('settings.mediaSettings.backends.unsavedChanges') : undefined"
        :data-backend="b.name"
      >
        <template v-if="restartPending.has(b.name)" #titleSuffix>
          <Badge variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
        </template>
        <template #actions>
          <div class="flex flex-wrap items-baseline justify-end gap-x-2 gap-y-1">
            <span class="text-[10px] px-1.5 py-0.5 rounded bg-admin-surface text-admin-muted uppercase tracking-wide">
              {{ b.type }}
            </span>
            <span v-if="b.name === config.selected_upload_backend" class="text-xs font-medium text-admin-accent-text whitespace-nowrap">
              {{ t('settings.mediaSettings.backends.defaultLabel') }}
            </span>
          </div>
        </template>

        <fieldset :disabled="backendBusy" class="m-0 p-0 border-0 min-w-0">
          <FormField v-slot="{ labelId }" layout="row" :label="t('settings.mediaSettings.backends.typeLabel')">
            <SearchSelect
              v-model="editing[b.name]!.type"
              :options="backendTypeOptions"
              :placeholder="t('settings.mediaSettings.backends.selectType')"
              :aria-labelledby="labelId"
              :disabled="backendBusy"
            />
          </FormField>

          <S3BackendFields
            v-if="editing[b.name]!.type === 's3'"
            v-model="editing[b.name]!"
            :has-access-key="b.has_access_key"
            :has-secret-key="b.has_secret_key"
            :missing="missing[b.name]"
          />

          <p v-if="b.upload_available && isBackendDirty(b)" class="mb-3 text-xs text-admin-warning-text">
            {{ t('settings.mediaSettings.backends.pauseUploadsWarning', { name: b.name }) }}
          </p>
          <div class="flex flex-wrap items-center justify-start sm:justify-end gap-2 pt-3 border-t border-admin-border">
            <button
              v-if="canMakeDefault(b)"
              class="btn-secondary text-xs sm:mr-auto"
              :disabled="backendBusy"
              @click="askMakeDefault(b)"
            >
              {{ t('settings.mediaSettings.backends.makeDefault') }}
            </button>
            <span v-if="savingDefault === b.name" class="text-xs text-admin-muted" role="status">
              {{ t('settings.mediaSettings.backends.savingDefault') }}
            </span>
            <button
              v-if="config.backends.length > 1 && b.name !== config.selected_upload_backend && config.upload_default !== null"
              class="btn-danger text-xs"
              :disabled="backendBusy"
              @click="askRemoveBackend(b.name)"
            >
              {{ t('settings.mediaSettings.backends.remove') }}
            </button>
            <button
              class="btn-primary text-xs"
              :disabled="backendBusy"
              @click="saveBackend(b.name)"
            >
              {{ t('settings.mediaSettings.backends.save') }}
            </button>
          </div>
        </fieldset>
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
          :disabled="backendBusy"
          @click="openNewForm"
        >
          <span class="i-carbon-add" aria-hidden="true" />
          {{ t('settings.mediaSettings.backends.addBackend') }}
        </button>
      </div>
      <SectionCard v-else :title="t('settings.mediaSettings.backends.newBackendTitle')">
        <fieldset :disabled="backendBusy" class="m-0 p-0 border-0 min-w-0">
          <FormField layout="row" :label="t('settings.mediaSettings.backends.nameLabel')" :hint="t('settings.mediaSettings.backends.nameHint')">
            <input
              v-model="newName"
              type="text"
              :placeholder="t('settings.mediaSettings.backends.namePlaceholder')"
              class="input-base font-mono"
            >
          </FormField>
          <FormField v-slot="{ labelId }" layout="row" :label="t('settings.mediaSettings.backends.typeLabel')">
            <SearchSelect v-model="newType" :options="backendTypeOptions" :placeholder="t('settings.mediaSettings.backends.selectType')" :aria-labelledby="labelId" :disabled="backendBusy" />
          </FormField>
          <S3BackendFields v-if="newType === 's3'" v-model="newFields" :missing="newMissing" />
          <div class="flex justify-end gap-2 pt-3 border-t border-admin-border">
            <button class="text-xs text-admin-muted hover:text-admin-muted" @click="showNewForm = false">
              {{ t('settings.mediaSettings.backends.cancel') }}
            </button>
            <button class="btn-primary text-xs" :disabled="backendBusy || !canAddBackend" @click="addBackend">
              {{ t('settings.mediaSettings.backends.add') }}
            </button>
          </div>
        </fieldset>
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
              <p v-if="key === DEFAULT_ALLOWANCE_KEY && allowanceTooSmall" :id="allowanceErrorId" role="alert" class="m-0 text-xs text-admin-danger-text">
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
              <FormField v-slot="{ labelId }" :label="t('settings.mediaSettings.migration.fromLabel')">
                <SearchSelect v-model="migrateSource" :options="migrateBackendOptions" disabled-key="notLoaded" :placeholder="t('settings.mediaSettings.migration.sourcePlaceholder')" :aria-labelledby="labelId">
                  <template #optionSuffix="{ option }">
                    <Badge v-if="option.notLoaded" variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
                  </template>
                </SearchSelect>
              </FormField>
            </div>
            <div class="flex items-center pt-5 text-admin-muted">
              <div class="i-carbon-arrow-right text-lg" />
            </div>
            <div class="flex-1">
              <FormField v-slot="{ labelId }" :label="t('settings.mediaSettings.migration.toLabel')">
                <SearchSelect v-model="migrateDest" :options="migrateBackendOptions" disabled-key="notLoaded" :placeholder="t('settings.mediaSettings.migration.destPlaceholder')" :aria-labelledby="labelId">
                  <template #optionSuffix="{ option }">
                    <Badge v-if="option.notLoaded" variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
                  </template>
                </SearchSelect>
              </FormField>
            </div>
          </div>

          <p v-if="migratesToS3" class="m-0 text-xs text-admin-warning-text" role="status">
            {{ t('settings.mediaSettings.migration.s3Warning') }}
          </p>

          <div class="flex items-center justify-between">
            <span class="text-sm text-admin-fg">{{ t('settings.mediaSettings.migration.deleteSourceLabel') }}</span>
            <ToggleSwitch v-model="migrateDeleteSource" :aria-label="t('settings.mediaSettings.migration.deleteSourceLabel')" />
          </div>

          <div class="flex items-center gap-3">
            <button
              class="btn-secondary text-xs"
              :disabled="backendBusy || !migrateSource || !migrateDest || migrateSource === migrateDest"
              @click="runDryRun"
            >
              {{ t('settings.mediaSettings.migration.preview') }}
            </button>
            <button
              class="btn-primary text-xs"
              :disabled="backendBusy || !migrateSource || !migrateDest || migrateSource === migrateDest"
              @click="runMigration"
            >
              {{ migrating ? t('settings.mediaSettings.migration.migrating') : t('settings.mediaSettings.migration.migrate') }}
            </button>
            <span v-if="migrateSource === migrateDest && migrateSource" class="text-xs text-admin-warning-text">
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
          <div v-if="migrateResult" class="rounded-lg p-3 text-sm" :class="migrateResult.failed.length ? 'bg-admin-warning-soft border border-admin-warning-border' : 'bg-admin-success-soft border border-admin-success-border'">
            <p :class="migrateResult.failed.length ? 'text-admin-warning-text' : 'text-admin-success-text'">
              {{ migrateResult.migrated }} {{ migrateResult.migrated === 1 ? t('settings.mediaSettings.migration.file') : t('settings.mediaSettings.migration.files') }} {{ t('settings.mediaSettings.migration.migrated') }}<template v-if="migrateResult.failed.length">, {{ migrateResult.failed.length }} {{ t('settings.mediaSettings.migration.failed') }}</template>
            </p>
            <ul v-if="migrateResult.failed.length" class="mt-2 mb-0 space-y-1 list-none p-0">
              <li v-for="f in migrateResult.failed" :key="f.filename" class="text-xs text-admin-warning-text">
                <span class="font-mono">{{ f.filename }}</span> — {{ f.error }}
              </li>
            </ul>
          </div>
        </div>
      </SectionCard>
    </div>

    <ConfirmModal
      v-if="pendingDefault"
      :title="t('settings.mediaSettings.backends.defaultConfirmTitle')"
      :subject="{ name: pendingDefault.name, label: t('settings.mediaSettings.backends.s3Label') }"
      :details="[
        t('settings.mediaSettings.backends.defaultPublic'),
        t(config.private_upload_default_with_s3
          ? 'settings.mediaSettings.backends.defaultPrivateKept'
          : 'settings.mediaSettings.backends.defaultPrivateBlocked'),
      ]"
      :confirm-label="t('settings.mediaSettings.backends.makeDefault')"
      variant="primary"
      @confirm="confirmMakeDefault"
      @cancel="pendingDefault = null"
    />

    <ConfirmModal
      v-if="removeBackendAction.pending.value"
      :title="t('settings.mediaSettings.backends.removeConfirmTitle')"
      :subject="{ name: removeBackendAction.pending.value, label: storageTypeLabel(removeBackendAction.pending.value) }"
      :confirm-label="t('settings.mediaSettings.backends.remove')"
      :loading="removeBackendAction.loading.value"
      variant="danger"
      @confirm="executeRemoveBackend"
      @cancel="removeBackendAction.cancel"
    />
  </template>
</template>
