<!-- Dialogs of the media page: post usage, delete and bulk delete confirmation, bulk and single-file move. -->
<script setup lang="ts">
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { AdminMediaEntry, MediaUsage, SpaceInfo } from '@/api/types'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'

defineProps<{
  selected: AdminMediaEntry | null
  usage: MediaUsage[]
  deleting: boolean
  bulkSelected: Set<string>
  bulkDeleting: boolean
  bulkMoving: boolean
  /** Why the last try in the open move dialog failed. */
  moveError: string
  spaces: SpaceInfo[]
}>()

const showUsageModal = defineModel<boolean>('showUsageModal', { required: true })
const confirmDelete = defineModel<boolean>('confirmDelete', { required: true })
const confirmBulkDelete = defineModel<boolean>('confirmBulkDelete', { required: true })
const showBulkMoveModal = defineModel<boolean>('showBulkMoveModal', { required: true })
const bulkMoveTarget = defineModel<string>('bulkMoveTarget', { required: true })
const showSingleMoveModal = defineModel<boolean>('showSingleMoveModal', { required: true })
const singleMoveTarget = defineModel<string>('singleMoveTarget', { required: true })

const emit = defineEmits<{
  delete: []
  bulkDelete: []
  bulkMove: []
  singleMove: []
}>()

const router = useRouter()
const { t } = useI18n()
</script>

<template>
  <!-- Usage modal -->
  <BaseModal
    v-if="showUsageModal && selected"
    :title="t('media.usedInPosts', { file: selected.filename, n: usage.length })"
    width="480px"
    @close="showUsageModal = false"
  >
    <div class="px-5 py-3 overflow-y-auto max-h-[60vh]">
      <a
        v-for="u in usage"
        :key="`${u.space}/${u.category}/${u.slug}`"
        class="flex items-center gap-3 py-2.5 border-b border-admin-border last:border-b-0 cursor-pointer hover:bg-admin-surface -mx-1 px-1 rounded transition-colors"
        @click="router.push(`/editor/${u.space}/${u.category}/${u.slug}`); showUsageModal = false"
      >
        <div class="min-w-0">
          <div class="text-sm font-medium text-admin-accent truncate">{{ u.title }}</div>
          <div class="text-xs text-admin-muted">{{ u.space }} / {{ u.category }} / {{ u.slug }}</div>
        </div>
      </a>
    </div>
  </BaseModal>

  <!-- Delete confirmation modal -->
  <ConfirmModal
    v-if="confirmDelete && selected"
    title="Delete file"
    :message="usage.length > 0
      ? `'${selected.filename}' is referenced in ${usage.length} post${usage.length === 1 ? '' : 's'}. Deleting it will break those references. This cannot be undone.`
      : `Delete '${selected.filename}'? This cannot be undone.`"
    confirm-label="Delete"
    :loading="deleting"
    @confirm="emit('delete')"
    @cancel="confirmDelete = false"
  />

  <!-- Bulk delete confirmation modal -->
  <ConfirmModal
    v-if="confirmBulkDelete"
    title="Delete files"
    :message="`Delete ${bulkSelected.size} file${bulkSelected.size === 1 ? '' : 's'}? This cannot be undone.`"
    confirm-label="Delete all"
    :loading="bulkDeleting"
    @confirm="emit('bulkDelete')"
    @cancel="confirmBulkDelete = false"
  />

  <!-- Bulk move modal -->
  <BaseModal
    v-if="showBulkMoveModal"
    title="Move files to space"
    :dismissible="!bulkMoving"
    @close="showBulkMoveModal = false"
  >
    <div class="px-5 py-4">
      <p class="text-sm text-admin-muted mb-3">
        Move {{ bulkSelected.size }} file{{ bulkSelected.size === 1 ? '' : 's' }} to:
      </p>
      <select
        v-model="bulkMoveTarget"
        class="input-base w-full text-sm"
      >
        <option value="">Shared (root)</option>
        <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
      </select>
      <div v-if="moveError" class="mt-4" role="alert">
        <ErrorBanner class="mb-0!" :message="moveError" :dismissible="false" />
      </div>
    </div>
    <template #footer>
      <button
        class="btn-secondary"
        :disabled="bulkMoving"
        @click="showBulkMoveModal = false"
      >
        Cancel
      </button>
      <button
        class="btn-primary"
        :disabled="bulkMoving"
        @click="emit('bulkMove')"
      >
        {{ bulkMoving ? 'Moving...' : 'Move' }}
      </button>
    </template>
  </BaseModal>

  <!-- Single-file move modal -->
  <BaseModal
    v-if="showSingleMoveModal && selected"
    title="Move file to space"
    :dismissible="!bulkMoving"
    @close="showSingleMoveModal = false"
  >
    <div class="px-5 py-4">
      <p class="text-sm text-admin-muted mb-1">
        Move <strong class="font-mono text-xs">{{ selected.filename }}</strong> to:
      </p>
      <select
        v-model="singleMoveTarget"
        class="input-base w-full text-sm mt-2"
      >
        <option value="">Shared (root)</option>
        <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
      </select>
      <div v-if="moveError" class="mt-4" role="alert">
        <ErrorBanner class="mb-0!" :message="moveError" :dismissible="false" />
      </div>
    </div>
    <template #footer>
      <button
        class="btn-secondary"
        :disabled="bulkMoving"
        @click="showSingleMoveModal = false"
      >
        Cancel
      </button>
      <button
        class="btn-primary"
        :disabled="bulkMoving"
        @click="emit('singleMove')"
      >
        {{ bulkMoving ? 'Moving...' : 'Move' }}
      </button>
    </template>
  </BaseModal>
</template>
