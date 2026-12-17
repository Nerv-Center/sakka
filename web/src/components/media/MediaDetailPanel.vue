<!-- Side column of the media page: the bulk selection summary, or the selected file's details. -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { AdminMediaEntry, MediaUsage, SpaceInfo } from '@/api/types'
import { formatSize } from '@/components/media/media-file'
import EmptyState from '@/components/ui/EmptyState.vue'
import MediaFileDetails, { type MediaFileDetailsFile } from '@/components/media/MediaFileDetails.vue'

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

const bulkTotalSize = computed(() => {
  let total = 0
  for (const f of props.files) {
    if (props.bulkSelected.has(f.filename)) total += f.size
  }
  return total
})

const selectedFile = computed<MediaFileDetailsFile | null>(() => props.selected && {
  ...props.selected,
  uploader: props.selected.uploaded_by_name,
})

// The edit right comes from the selected file's metadata response; until it
// arrives the fields stay read-only.
const canEdit = ref(false)
watch(() => props.selected?.filename, () => { canEdit.value = false })

function toggleSelectedVisibility() {
  if (props.selected) emit('toggleVisibility', props.selected)
}

function openRecentEncodes() {
  if (props.selected) void router.push({ path: '/admin/baitai', query: { media: props.selected.filename } })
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
    <MediaFileDetails
      v-if="selected"
      :file="selectedFile!"
      :can-edit="canEdit"
      :usage="usage"
      :usage-loading="usageLoading"
      :show-backend="hasMultipleBackends"
      @loaded="metadata => canEdit = metadata.can_edit"
      @open-preview="emit('openPreview')"
      @toggle-visibility="toggleSelectedVisibility"
      @show-all-usage="showUsageModal = true"
    >
      <template #actions>
        <div class="grid grid-cols-2 gap-2 px-3.5 pb-3.5">
          <button
            class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors cursor-pointer"
            @click="openRecentEncodes"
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
      </template>
    </MediaFileDetails>

    <!-- No file selected -->
    <div v-else data-testid="media-empty-detail" class="hidden bg-admin-surface rounded-lg border border-admin-border md:block">
      <EmptyState compact>No file selected.</EmptyState>
    </div>
  </div>
</template>
