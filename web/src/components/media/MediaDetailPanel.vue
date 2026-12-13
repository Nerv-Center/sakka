<!-- Side column of the media page: the bulk selection summary, or the selected file's details. -->
<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useUiDates } from '@/composables/useUiDates'
import type { AdminMediaEntry, MediaUsage, SpaceInfo } from '@/api/types'
import { classifyMedia, mediaIcon, isPreviewable } from '@/utils/mediaTypes'
import { formatSize, isImage, isVideo } from '@/components/media/media-file'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  files: AdminMediaEntry[]
  bulkMode: boolean
  bulkSelected: Set<string>
  bulkDownloading: boolean
  spaces: SpaceInfo[]
  selected: AdminMediaEntry | null
  hasMultipleBackends: boolean
  usage: MediaUsage[]
  usageLoading: boolean
}>()

const bulkMoveTarget = defineModel<string>('bulkMoveTarget', { required: true })
const showBulkMoveModal = defineModel<boolean>('showBulkMoveModal', { required: true })
const confirmBulkDelete = defineModel<boolean>('confirmBulkDelete', { required: true })
const showUsageModal = defineModel<boolean>('showUsageModal', { required: true })
const singleMoveTarget = defineModel<string>('singleMoveTarget', { required: true })
const showSingleMoveModal = defineModel<boolean>('showSingleMoveModal', { required: true })
const confirmDelete = defineModel<boolean>('confirmDelete', { required: true })

const emit = defineEmits<{
  encode: []
  download: []
  deselectAll: []
  openPreview: []
  toggleVisibility: [entry: AdminMediaEntry]
}>()

const router = useRouter()
const { t } = useI18n()
const { date: formatDate, dateTime } = useUiDates()

const bulkTotalSize = computed(() => {
  let total = 0
  for (const f of props.files) {
    if (props.bulkSelected.has(f.filename)) total += f.size
  }
  return total
})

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
  <!-- Bulk summary panel -->
  <div
    v-if="bulkMode"
    class="w-full shrink-0 bg-admin-surface rounded-lg border border-admin-border p-4 self-start md:sticky md:top-0 md:w-[260px]"
  >
    <div class="text-center">
      <div class="text-4xl font-bold text-admin-accent leading-tight">{{ bulkSelected.size }}</div>
      <div class="text-sm text-admin-muted mb-3">files selected</div>
      <div class="text-[11px] text-admin-muted mb-5">Total size: {{ formatSize(bulkTotalSize) }}</div>
      <div class="flex flex-col gap-2">
        <button
          data-testid="encode-selected-media"
          class="w-full px-3 py-2 text-sm font-semibold rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity flex items-center justify-center gap-1.5"
          @click="emit('encode')"
        >
          <div class="i-carbon-media-library text-base"></div>
          Encode
        </button>
        <button
          class="w-full px-3 py-2 text-sm font-semibold rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity flex items-center justify-center gap-1.5"
          :disabled="bulkDownloading"
          @click="emit('download')"
        >
          <div class="i-carbon-download text-base"></div>
          {{ bulkDownloading ? 'Downloading...' : 'Download as ZIP' }}
        </button>
        <button
          v-if="spaces.length > 0"
          class="w-full px-3 py-2 text-sm font-semibold rounded-md border border-admin-border text-admin-fg hover:bg-admin-surface cursor-pointer transition-colors flex items-center justify-center gap-1.5"
          @click="bulkMoveTarget = ''; showBulkMoveModal = true"
        >
          <div class="i-carbon-folder-move-to text-base"></div>
          Move to...
        </button>
        <button
          class="w-full px-3 py-2 text-sm font-semibold rounded-md border border-admin-danger-border text-admin-danger-text hover:bg-admin-danger-soft cursor-pointer transition-colors flex items-center justify-center gap-1.5"
          @click="confirmBulkDelete = true"
        >
          <div class="i-carbon-trash-can text-base"></div>
          {{ t('media.deleteFiles', { n: bulkSelected.size }) }}
        </button>
        <button
          class="w-full px-3 py-1.5 text-sm rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface cursor-pointer transition-colors"
          @click="emit('deselectAll')"
        >
          Deselect all
        </button>
      </div>
    </div>
  </div>

  <!-- Detail panel (always visible) -->
  <div
    v-if="!bulkMode"
    data-testid="media-detail-panel"
    class="w-full shrink-0 self-start md:sticky md:top-0 md:w-[260px]"
  >
    <!-- File selected -->
    <div v-if="selected" class="bg-admin-surface rounded-lg border border-admin-border overflow-hidden">
      <!-- Preview -->
      <div
        class="aspect-square bg-admin-surface flex items-center justify-center overflow-hidden relative group"
        :class="isPreviewable(selected.filename) ? 'cursor-pointer' : ''"
        @click="isPreviewable(selected.filename) && emit('openPreview')"
      >
        <template v-if="isImage(selected.filename)">
          <img :src="selected.url" :alt="selected.filename" class="w-full h-full object-cover">
        </template>
        <template v-else-if="isVideo(selected.filename)">
          <video :src="selected.url" class="w-full h-full object-contain bg-black" muted></video>
        </template>
        <template v-else>
          <div :class="mediaIcon(classifyMedia(selected.filename))" class="text-5xl text-admin-muted"></div>
        </template>
        <div
          v-if="isPreviewable(selected.filename)"
          class="absolute bottom-2 right-2 w-7 h-7 rounded bg-black/50 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
        >
          <div class="i-carbon-maximize text-sm"></div>
        </div>
      </div>

      <div class="p-3.5">
        <!-- Filename -->
        <div class="text-[13px] font-semibold text-admin-fg break-all">{{ selected.filename }}</div>

        <!-- Metadata -->
        <div class="mt-2">
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Type</span>
            <span class="text-admin-fg font-medium">{{ selected.content_type }}</span>
          </div>
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Size</span>
            <span class="text-admin-fg font-medium">{{ formatSize(selected.size) }}</span>
          </div>
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Uploaded</span>
            <span class="text-admin-fg font-medium" :title="dateTime(selected.uploaded_at)">{{ formatDate(selected.uploaded_at) }}</span>
          </div>
          <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">By</span>
            <span class="text-admin-fg font-medium">{{ selected.uploaded_by_name || '—' }}</span>
          </div>
          <div v-if="hasMultipleBackends" class="flex justify-between text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Backend</span>
            <span class="text-admin-fg font-medium">{{ selected.backend }}</span>
          </div>
          <div class="flex justify-between items-center text-[11px] py-1 border-b border-admin-border">
            <span class="text-admin-muted">Visibility</span>
            <button
              class="flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors cursor-pointer border-0 bg-transparent"
              :class="selected.is_private
                ? 'text-admin-warning-text bg-admin-warning-soft hover:underline'
                : 'text-admin-muted bg-admin-surface hover:bg-admin-accent-soft'"
              :title="selected.is_private ? t('media.private.makePublic') : t('media.private.makePrivate')"
              :data-testid="`media-toggle-private-${selected.filename}`"
              @click.stop="emit('toggleVisibility', selected)"
            >
              <div :class="selected.is_private ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="text-xs"></div>
              {{ selected.is_private ? t('media.private.makePublic') : t('media.private.makePrivate') }}
            </button>
          </div>
        </div>

        <!-- S3 private limitation warning -->
        <div
          v-if="selected.is_private && selected.backend_kind === 's3'"
          class="mt-2 text-[10px] text-admin-warning-text bg-admin-warning-soft px-2.5 py-1.5 rounded"
          :data-testid="`media-s3-private-warning-${selected.filename}`"
        >
          {{ t('media.private.s3LimitationWarning') }}
        </div>

        <!-- Typst snippet -->
        <div class="flex items-center gap-1.5 mt-2.5">
          <div class="flex-1 text-[11px] font-mono bg-admin-surface px-2 py-1.5 rounded text-admin-muted truncate">
            #media("{{ selected.filename }}")
          </div>
          <button
            class="w-7 h-7 flex items-center justify-center rounded text-admin-muted hover:text-admin-accent-text hover:bg-admin-accent-soft transition-colors cursor-pointer shrink-0 border-0 bg-transparent"
            :title="snippetCopied ? 'Copied!' : 'Copy Typst snippet'"
            @click="copySnippet(selected.filename)"
          >
            <div :class="snippetCopied ? 'i-carbon-checkmark' : 'i-carbon-copy'" class="text-sm"></div>
          </button>
        </div>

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
              @click="showUsageModal = true"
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
      </div>

      <!-- Actions -->
      <div class="grid grid-cols-2 gap-2 px-3.5 pb-3.5">
        <button
          class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors cursor-pointer"
          @click="router.push({ path: '/admin/baitai', query: { media: selected.filename } })"
        >
          Recent encodes
        </button>
        <button
          data-testid="encode-single-media"
          class="px-3 py-1.5 text-xs font-medium rounded-md bg-admin-accent text-admin-accent-fg hover:opacity-90 transition-opacity cursor-pointer border-0"
          @click="emit('encode')"
        >
          Encode
        </button>
        <button
          v-if="spaces.length > 0"
          class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors cursor-pointer"
          @click="singleMoveTarget = ''; showSingleMoveModal = true"
        >
          Move
        </button>
        <button
          class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-admin-danger-text hover:bg-admin-danger-soft hover:border-admin-danger-border transition-colors cursor-pointer"
          @click="confirmDelete = true"
        >
          Delete
        </button>
      </div>
    </div>

    <!-- No file selected -->
    <div v-else data-testid="media-empty-detail" class="hidden bg-admin-surface rounded-lg border border-admin-border md:block">
      <EmptyState compact>No file selected.</EmptyState>
    </div>
  </div>
</template>
