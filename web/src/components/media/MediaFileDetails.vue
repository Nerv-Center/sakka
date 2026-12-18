<!-- One media file's details: preview with its focal point, the Tags tab (tags and Rating), the Description tab (alt text and caption) and the File
     tab (file facts, visibility, Typst snippet and usage). Each value saves on its own, with only that field sent. -->
<script lang="ts">
import { ref } from 'vue'

type DetailsTab = 'tags' | 'description' | 'file'

/** The open tab, kept when another file is selected or the panel is opened again. */
const openTab = ref<DetailsTab>('tags')

export interface MediaFileDetailsFile {
  filename: string
  url: string
  size: number
  content_type: string
  is_private: boolean
  uploaded_at?: number
  uploader?: string | null
  /** Storage backend name, shown when `showBackend` is set. */
  backend?: string
  backend_kind?: 'local' | 's3'
}
</script>

<script setup lang="ts">
import { computed, reactive, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useUiDates } from '@/composables/useUiDates'
import { useMediaFileDetailsI18n } from '@/composables/useMediaFileDetailsI18n'
import { rememberLibraryAlt } from '@/composables/useLibraryAlt'
import { getMediaMetadata, updateMediaMetadata, type FocalPoint, type MediaMetadata, type MediaMetadataPatch } from '@/api/media-metadata'
import type { MediaUsage } from '@/api/types'
import { classifyMedia, mediaIcon, isPreviewable } from '@/utils/mediaTypes'
import { formatSize, isImage, isVideo } from '@/components/media/media-file'
import { toErrorMessage } from '@/utils/error'
import TabBar from '@/components/ui/TabBar.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FocalPointPicker from '@/components/media/FocalPointPicker.vue'
import MediaTagsTab from '@/components/media/MediaTagsTab.vue'
import { enqueueFileSave, saveFailureReason } from '@/components/media/media-save-queue'
import { dismissChange, failedChanges, failedFiles, retryChange, type TagChange } from '@/components/media/media-tags-store'

const props = withDefaults(defineProps<{
  file: MediaFileDetailsFile
  canEdit: boolean
  /** Posts that use the file; the usage list is left out when this is not given. */
  usage?: MediaUsage[]
  usageLoading?: boolean
  showBackend?: boolean
}>(), { usage: undefined, usageLoading: false, showBackend: false })

const emit = defineEmits<{
  /** The file's metadata arrived; `can_edit` says whether the signed-in user may change it. */
  loaded: [metadata: MediaMetadata]
  openPreview: []
  toggleVisibility: []
  showAllUsage: []
}>()

defineSlots<{ actions?: () => unknown }>()

const router = useRouter()
const { t: globalT } = useI18n()
const { t } = useMediaFileDetailsI18n()
const { date: formatDate, dateTime } = useUiDates()

type Field = 'alt_text' | 'caption' | 'focal'
type Failure = { reason: string; patch: MediaMetadataPatch }

/** The values last loaded or saved, the baseline a field is compared with before it saves. */
const saved = ref<MediaMetadata | null>(null)
const loadError = ref('')
const altText = ref('')
const caption = ref('')
const focal = ref<FocalPoint | null>(null)
/**
 * Failed saves by file name and field: the server's reason and the patch Retry sends again, which holds the unsaved value.
 * An entry stays until its save succeeds or is dismissed, also while another file is shown.
 */
const failed = reactive<Record<string, Partial<Record<Field, Failure>>>>({})
const failures = computed(() => failed[props.file.filename] ?? {})
const otherFailureKeys = { alt_text: 'otherAltTextFailed', caption: 'otherCaptionFailed', focal: 'otherFocalFailed' } as const
/**
 * The failed saves the open tab does not show: those of the files that are not shown, and, for the shown file, alt
 * text and caption while another tab is open (the focal point sits under the preview on every tab).
 */
const otherFailures = computed(() => Object.entries(failed)
  .flatMap(([filename, fields]) => (Object.keys(fields) as Field[])
    .filter(field => filename !== props.file.filename || (field !== 'focal' && openTab.value !== 'description'))
    .map(field => ({
    filename, field, message: t(`mediaFileDetails.${otherFailureKeys[field]}`, { file: filename, reason: fields[field]!.reason }),
  }))))

const editable = computed(() => props.canEdit && saved.value !== null)

/** Failed tag saves that the open tab does not show: those of other files, and of this one while another tab is open. */
const tagFailures = computed(() => failedFiles()
  .filter(filename => filename !== props.file.filename || openTab.value !== 'tags')
  .flatMap(filename => failedChanges(filename).map(change => ({
    filename, key: change.key, message: tagFailureMessage(filename, change),
  }))))

/** Names the change that failed: the tag added or removed, or the Rating. */
function tagFailureMessage(file: string, change: TagChange): string {
  const reason = change.reason ?? ''
  if (change.key === 'rating') return t('mediaFileDetails.ratingNotSaved', { file, reason })
  const key = change.key.startsWith('add:') ? 'mediaFileDetails.tagNotAdded' : 'mediaFileDetails.tagNotRemoved'
  return t(key, { name: change.label ?? '', file, reason })
}

function setFailure(filename: string, field: Field, failure: Failure) {
  failed[filename] ??= {}
  failed[filename]![field] = failure
}

function clearFailure(filename: string, field: Field) {
  const fields = failed[filename]
  if (!fields) return
  delete fields[field]
  if (Object.keys(fields).length === 0) delete failed[filename]
}

/** Shows a file's values: the loaded ones, where an unsaved value of a failed save replaces its field. */
function show(filename: string, metadata: MediaMetadata | null) {
  const unsaved = failed[filename]
  altText.value = unsaved?.alt_text ? unsaved.alt_text.patch.alt_text ?? '' : metadata?.alt_text ?? ''
  caption.value = unsaved?.caption ? unsaved.caption.patch.caption ?? '' : metadata?.caption ?? ''
  focal.value = unsaved?.focal ? unsaved.focal.patch.focal ?? null : metadata?.focal ?? null
}

let loadToken = 0
async function load(filename: string) {
  const token = ++loadToken
  saved.value = null
  loadError.value = ''
  show(filename, null)
  try {
    const metadata = await getMediaMetadata(filename)
    if (token !== loadToken) return
    saved.value = metadata
    show(filename, metadata)
    emit('loaded', metadata)
  } catch (e: unknown) {
    if (token !== loadToken) return
    loadError.value = t('mediaFileDetails.loadFailed', { reason: toErrorMessage(e, t('mediaFileDetails.unknownError')) })
  }
}

watch(() => props.file.filename, filename => { void load(filename) }, { immediate: true })

function reasonOf(e: unknown): string {
  return saveFailureReason(e, t('mediaFileDetails.conflict'), t('mediaFileDetails.unknownError'))
}

function save(filename: string, field: Field, patch: MediaMetadataPatch): Promise<void> {
  return enqueueFileSave(filename, async () => {
    try {
      const metadata = await updateMediaMetadata(filename, patch)
      clearFailure(filename, field)
      if (field === 'alt_text') rememberLibraryAlt(filename, metadata.alt_text ?? null)
      // Only the file that is shown has fields to update.
      if (filename !== props.file.filename || saved.value === null) return
      saved.value = metadata
      // Keep what the user typed since the save started; otherwise show the stored value.
      if (field === 'alt_text' && altText.value === patch.alt_text) altText.value = metadata.alt_text ?? ''
      if (field === 'caption' && caption.value === patch.caption) caption.value = metadata.caption ?? ''
      if (field === 'focal') focal.value = metadata.focal ?? null
    } catch (e: unknown) {
      setFailure(filename, field, { reason: reasonOf(e), patch })
    }
  })
}

function retry(filename: string, field: Field) {
  const failure = failed[filename]?.[field]
  if (failure) void save(filename, field, failure.patch)
}

function handleAltTextBlur() {
  if (!editable.value) return
  if (altText.value === (saved.value?.alt_text ?? '')) { clearFailure(props.file.filename, 'alt_text'); return }
  void save(props.file.filename, 'alt_text', { alt_text: altText.value })
}

function handleCaptionBlur() {
  if (!editable.value) return
  if (caption.value === (saved.value?.caption ?? '')) { clearFailure(props.file.filename, 'caption'); return }
  void save(props.file.filename, 'caption', { caption: caption.value })
}

function handleFocalChange(point: FocalPoint | null) {
  const current = saved.value?.focal ?? null
  if (!editable.value) return
  if (point?.x === current?.x && point?.y === current?.y) { clearFailure(props.file.filename, 'focal'); return }
  focal.value = point
  void save(props.file.filename, 'focal', { focal: point })
}

const tabs = computed(() => [
  { id: 'tags', label: t('mediaFileDetails.tabTags'), domId: 'media-file-tab-tags', controls: 'media-file-panel-tags' },
  { id: 'description', label: t('mediaFileDetails.tabDescription'), domId: 'media-file-tab-description', controls: 'media-file-panel-description' },
  { id: 'file', label: t('mediaFileDetails.tabFile'), domId: 'media-file-tab-file', controls: 'media-file-panel-file' },
])

function handleTabChange(id: string) {
  if (id === 'tags' || id === 'description' || id === 'file') openTab.value = id
}

// Snippet copied feedback
const snippetCopied = ref(false)
async function copySnippet(filename: string) {
  try {
    await navigator.clipboard.writeText(`#media("${filename}")`)
    snippetCopied.value = true
    setTimeout(() => { snippetCopied.value = false }, 1500)
  } catch { /* clipboard API not available */ }
}
</script>

<template>
  <div data-testid="media-file-details" class="bg-admin-surface rounded-lg border border-admin-border overflow-hidden">
    <!-- Failed saves that no open field shows: other files', and this file's from a tab that is not open -->
    <div v-if="otherFailures.length || tagFailures.length" class="px-3.5 pt-3.5">
      <ErrorBanner
        v-for="failure in tagFailures" :key="`tags:${failure.filename}:${failure.key}`"
        data-testid="media-other-tags-failure" class="!mb-2" :message="failure.message"
        @dismiss="dismissChange(failure.filename, failure.key)"
      >
        <button type="button" class="p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer" @click="retryChange(failure.filename, failure.key, reasonOf)">{{ t('mediaFileDetails.retry') }}</button>
      </ErrorBanner>
      <ErrorBanner
        v-for="failure in otherFailures" :key="`${failure.filename}:${failure.field}`"
        data-testid="media-other-failure" class="!mb-2" :message="failure.message"
        @dismiss="clearFailure(failure.filename, failure.field)"
      >
        <button type="button" class="p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer" @click="retry(failure.filename, failure.field)">{{ t('mediaFileDetails.retry') }}</button>
      </ErrorBanner>
    </div>
    <!-- Preview; an image carries its focal point under it -->
    <template v-if="isImage(file.filename)">
      <FocalPointPicker
        :src="file.url" :alt="file.filename" cover :model-value="focal" :disabled="!editable"
        @update:model-value="handleFocalChange"
      >
        <template #overlay>
          <button
            type="button"
            class="absolute inset-0 w-full h-full p-0 border-0 bg-transparent cursor-pointer group"
            :aria-label="t('mediaFileDetails.openPreview')"
            @click="emit('openPreview')"
          >
            <span class="absolute bottom-2 right-2 w-7 h-7 rounded bg-black/50 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100 transition-opacity">
              <span class="i-carbon-maximize text-sm" aria-hidden="true" />
            </span>
          </button>
        </template>
      </FocalPointPicker>
      <div v-if="failures.focal" data-testid="media-focal-error" class="mx-3.5">
        <div class="flex items-center gap-2 mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text">
          <span>{{ t('mediaFileDetails.saveFailed', { reason: failures.focal.reason }) }}</span>
          <button type="button" class="ml-auto shrink-0 p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer" @click="retry(file.filename, 'focal')">{{ t('mediaFileDetails.retry') }}</button>
        </div>
      </div>
    </template>
    <div
      v-else
      class="aspect-square bg-admin-surface flex items-center justify-center overflow-hidden relative group"
      :class="isPreviewable(file.filename) ? 'cursor-pointer' : ''"
      @click="isPreviewable(file.filename) && emit('openPreview')"
    >
      <template v-if="isVideo(file.filename)">
        <video :src="file.url" class="w-full h-full object-contain bg-black" muted></video>
      </template>
      <template v-else>
        <div :class="mediaIcon(classifyMedia(file.filename))" class="text-5xl text-admin-muted"></div>
      </template>
      <div
        v-if="isPreviewable(file.filename)"
        class="absolute bottom-2 right-2 w-7 h-7 rounded bg-black/50 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
      >
        <div class="i-carbon-maximize text-sm"></div>
      </div>
    </div>

    <div class="p-3.5">
      <div class="text-[13px] font-semibold text-admin-fg break-all">{{ file.filename }}</div>

      <div class="mt-2.5 -mx-3.5 px-1">
        <TabBar :model-value="openTab" :tabs="tabs" :label="t('mediaFileDetails.tabsLabel')" size="sm" @update:model-value="handleTabChange" />
      </div>

      <div v-if="loadError" class="flex items-center gap-2 mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text" data-testid="media-metadata-load-error">{{ loadError }}</div>

      <!-- Tags -->
      <div v-if="openTab === 'tags'" id="media-file-panel-tags" role="tabpanel" aria-labelledby="media-file-tab-tags">
        <MediaTagsTab :filename="file.filename" />
      </div>

      <!-- Description -->
      <div v-else-if="openTab === 'description'" id="media-file-panel-description" role="tabpanel" aria-labelledby="media-file-tab-description">
        <div class="mt-3">
          <label for="media-alt-text" class="block text-[11px] font-semibold text-admin-fg mb-1">{{ t('mediaFileDetails.altText') }}</label>
          <textarea
            id="media-alt-text" v-model="altText" data-testid="media-alt-text" rows="5" maxlength="1000"
            class="input-base text-xs resize-none" :disabled="!editable" @blur="handleAltTextBlur"
          />
          <div v-if="failures.alt_text" data-testid="media-alt-text-error" class="flex items-center gap-2 mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text">
            <span>{{ t('mediaFileDetails.saveFailed', { reason: failures.alt_text.reason }) }}</span>
            <button type="button" class="ml-auto shrink-0 p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer" @click="retry(file.filename, 'alt_text')">{{ t('mediaFileDetails.retry') }}</button>
          </div>
        </div>
        <div class="mt-3">
          <label for="media-caption" class="block text-[11px] font-semibold text-admin-fg mb-1">{{ t('mediaFileDetails.caption') }}</label>
          <textarea
            id="media-caption" v-model="caption" data-testid="media-caption" rows="3" maxlength="2000"
            class="input-base text-xs resize-none" :disabled="!editable" @blur="handleCaptionBlur"
          />
          <div v-if="failures.caption" data-testid="media-caption-error" class="flex items-center gap-2 mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text">
            <span>{{ t('mediaFileDetails.saveFailed', { reason: failures.caption.reason }) }}</span>
            <button type="button" class="ml-auto shrink-0 p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer" @click="retry(file.filename, 'caption')">{{ t('mediaFileDetails.retry') }}</button>
          </div>
        </div>
      </div>

      <!-- File -->
      <div v-else id="media-file-panel-file" role="tabpanel" aria-labelledby="media-file-tab-file">
        <div class="mt-2">
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Type</span>
            <span class="text-admin-fg font-medium">{{ file.content_type }}</span>
          </div>
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Size</span>
            <span class="text-admin-fg font-medium">{{ formatSize(file.size) }}</span>
          </div>
          <div v-if="file.uploaded_at !== undefined" class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Uploaded</span>
            <span class="text-admin-fg font-medium" :title="dateTime(file.uploaded_at)">{{ formatDate(file.uploaded_at) }}</span>
          </div>
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">By</span>
            <span class="text-admin-fg font-medium">{{ file.uploader || '—' }}</span>
          </div>
          <div v-if="showBackend" class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Backend</span>
            <span class="text-admin-fg font-medium">{{ file.backend }}</span>
          </div>
          <div class="flex justify-between items-center text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Visibility</span>
            <button
              v-if="canEdit"
              class="flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors cursor-pointer border-0"
              :class="file.is_private
                ? 'text-admin-warning-text bg-admin-warning-soft hover:underline'
                : 'text-admin-muted bg-admin-surface hover:bg-admin-accent-soft'"
              :title="file.is_private ? globalT('media.private.makePublic') : globalT('media.private.makePrivate')"
              :data-testid="`media-toggle-private-${file.filename}`"
              @click.stop="emit('toggleVisibility')"
            >
              <div :class="file.is_private ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="text-xs"></div>
              {{ file.is_private ? globalT('media.private.makePublic') : globalT('media.private.makePrivate') }}
            </button>
            <span v-else data-testid="media-visibility" class="text-admin-fg font-medium">{{ file.is_private ? t('mediaFileDetails.private') : t('mediaFileDetails.public') }}</span>
          </div>
        </div>

        <!-- S3 private limitation warning -->
        <div
          v-if="file.is_private && file.backend_kind === 's3'"
          class="mt-2 text-[10px] text-admin-warning-text bg-admin-warning-soft px-2.5 py-1.5 rounded"
          :data-testid="`media-s3-private-warning-${file.filename}`"
        >
          {{ globalT('media.private.s3LimitationWarning') }}
        </div>

        <!-- Typst snippet -->
        <div class="flex items-center gap-1.5 mt-2.5">
          <div class="flex-1 text-[11px] font-mono bg-admin-surface px-2 py-1.5 rounded text-admin-muted truncate">
            #media("{{ file.filename }}")
          </div>
          <button
            class="w-7 h-7 flex items-center justify-center rounded text-admin-muted hover:text-admin-accent-text hover:bg-admin-accent-soft transition-colors cursor-pointer shrink-0 border-0 bg-transparent"
            :title="snippetCopied ? 'Copied!' : 'Copy Typst snippet'"
            @click="copySnippet(file.filename)"
          >
            <div :class="snippetCopied ? 'i-carbon-checkmark' : 'i-carbon-copy'" class="text-sm"></div>
          </button>
        </div>

        <template v-if="usage">
          <!-- Usage -->
          <div class="mt-3">
            <div v-if="usageLoading" class="text-[11px] text-admin-muted italic">Scanning usage...</div>
            <template v-else>
              <div class="text-[11px] font-semibold text-admin-fg mb-1">
                {{ usage.length === 0 ? 'Not used in any posts' : `Used in ${usage.length} post${usage.length === 1 ? '' : 's'}` }}
              </div>
              <ul v-if="usage.length > 0" class="list-none p-0 m-0">
                <li
                  v-for="u in usage.slice(0, 2)"
                  :key="`${u.space}/${u.category}/${u.slug}`"
                  class="text-[11px] py-0.5 truncate"
                >
                  <span class="text-admin-muted mr-1.5">&bull;</span>
                  <a
                    class="text-admin-accent hover:underline cursor-pointer"
                    @click="router.push(`/editor/${u.space}/${u.category}/${u.slug}`)"
                  >{{ u.title }}</a>
                </li>
              </ul>
              <button
                v-if="usage.length > 2"
                class="text-[10px] text-admin-accent hover:underline mt-0.5 pl-3 cursor-pointer bg-transparent border-0 p-0"
                @click="emit('showAllUsage')"
              >
                and {{ usage.length - 2 }} more...
              </button>
            </template>
          </div>

          <!-- Usage warning -->
          <div
            v-if="usage.length > 0"
            class="mt-3 text-[10px] text-admin-danger-text bg-admin-danger-soft px-2.5 py-1.5 rounded"
          >
            Referenced in {{ usage.length }} post{{ usage.length === 1 ? '' : 's' }} — deletion will break {{ usage.length === 1 ? 'that reference' : 'those references' }}.
          </div>
        </template>
      </div>
    </div>

    <slot name="actions" />
  </div>
</template>

