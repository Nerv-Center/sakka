<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  deleteList, getEditorList, getListDeleteImpact, updateList,
  type EditorList, type ListOwnerSpace,
} from '@/api/tag-lists'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import TabBar from '@/components/ui/TabBar.vue'
import { toErrorMessage } from '@/utils/error'
import { failureText } from './failure'
import ListIconPicker from './ListIconPicker.vue'
import NameDialog from './NameDialog.vue'
import TagListKindsTab from './TagListKindsTab.vue'
import TagListSpacesTab from './TagListSpacesTab.vue'
import TagListTagsTab from './TagListTagsTab.vue'
import { listDeleteMessage } from './impact-text'

/**
 * One list for its owner: icon, name, delete, and the Tags, Kinds and Spaces tabs. `space` is the owning space's slug,
 * or null for an instance list. The built-in list can only have its tags renamed and given aliases.
 */
const props = defineProps<{ space: ListOwnerSpace; list: number; backLabel: string; spaceName?: string }>()
const emit = defineEmits<{ back: []; deleted: [] }>()
const { t } = useI18n()

const detail = ref<EditorList | null>(null)
const loading = ref(true)
const error = ref('')
const tab = ref('tags')

async function load() {
  try {
    detail.value = await getEditorList(props.space, props.list)
  } catch (e) {
    error.value = toErrorMessage(e, t('tagLists.editor.notFound'))
  } finally {
    loading.value = false
  }
}
onMounted(load)

const builtin = computed(() => detail.value?.builtin != null)
const blocked = computed(() => detail.value !== null && !detail.value.can_delete_or_merge && !builtin.value)
const tabs = computed(() => {
  const found = detail.value
  if (!found) return []
  const base = [
    { id: 'tags', label: t('tagLists.editor.tabTags'), count: found.tags },
    { id: 'kinds', label: t('tagLists.editor.tabKinds'), count: found.kinds.length },
  ]
  return builtin.value ? base : [...base, { id: 'spaces', label: t('tagLists.editor.tabSpaces') }]
})
const ownerLabel = computed(() =>
  detail.value?.owner === 'space' ? t('tagLists.editor.ownerSpace', { space: props.spaceName }) : t('tagLists.editor.ownerInstance'))

async function setIcon(icon: string) {
  if (!detail.value) return
  error.value = ''
  try {
    await updateList(props.space, props.list, { icon })
    detail.value = { ...detail.value, icon }
  } catch (e) {
    error.value = failureText(t, 'tagLists.editor.iconSaveFailed', e)
  }
}

// --- Rename
const renaming = ref(false)
async function rename(name: string) {
  await updateList(props.space, props.list, { name })
}
async function renamed() {
  renaming.value = false
  await load()
}

// --- Delete
const deleting = ref<string[] | null>(null)
const deleteBusy = ref(false)
async function askDelete() {
  if (!detail.value) return
  error.value = ''
  try {
    deleting.value = listDeleteMessage(t, await getListDeleteImpact(props.space, props.list))
  } catch (e) {
    error.value = failureText(t, 'tagLists.editor.listDeleteFailed', e)
  }
}
async function confirmDelete() {
  deleteBusy.value = true
  try {
    await deleteList(props.space, props.list)
    deleting.value = null
    emit('deleted')
  } catch (e) {
    deleting.value = null
    error.value = failureText(t, 'tagLists.editor.listDeleteFailed', e)
  } finally {
    deleteBusy.value = false
  }
}
</script>

<template>
  <div class="min-w-0" data-testid="tag-list-editor">
    <button type="button" class="back-link" @click="emit('back')">
      <span class="i-carbon-arrow-left" aria-hidden="true" />{{ backLabel }}
    </button>
    <LoadingPlaceholder v-if="loading" :text="t('tagLists.loading')" />
    <template v-else>
      <ErrorBanner v-if="error" :message="error" :dismissible="detail !== null" @dismiss="error = ''" />
      <template v-if="detail">
        <div class="flex flex-wrap items-center gap-3 mb-4">
          <ListIconPicker :model-value="detail.icon" :disabled="builtin" @update:model-value="setIcon" />
          <h2 class="m-0 text-xl font-semibold text-admin-fg break-words min-w-0">{{ detail.name }}</h2>
          <span class="text-sm text-admin-muted">{{ ownerLabel }}</span>
          <div class="flex-1" />
          <template v-if="!builtin">
            <button type="button" class="btn-secondary" @click="renaming = true">{{ t('tagLists.renameList') }}</button>
            <span :title="blocked ? t('tagLists.editor.adminOnly') : undefined">
              <button type="button" class="btn-secondary text-admin-danger-text flex items-center gap-1.5" :disabled="!detail.can_delete_or_merge" @click="askDelete">
                <span class="i-carbon-trash-can" aria-hidden="true" />{{ t('tagLists.deleteList') }}
              </button>
            </span>
          </template>
        </div>
        <p v-if="blocked" class="text-sm text-admin-muted mt-0 mb-4">{{ t('tagLists.editor.blocked', detail.other_spaces_using) }}</p>

        <TabBar v-model="tab" :tabs="tabs" :label="t('tagLists.editor.tabs')" class="mb-4" />
        <TagListTagsTab
          v-if="tab === 'tags'" :space="space" :list="list" :kinds="detail.kinds"
          :can-delete-or-merge="detail.can_delete_or_merge" :builtin="builtin" @changed="load"
        />
        <TagListKindsTab v-else-if="tab === 'kinds'" :space="space" :list="list" :kinds="detail.kinds" :builtin="builtin" @changed="load" />
        <TagListSpacesTab v-else-if="tab === 'spaces' && !builtin" :space="space" :list="list" @changed="load" />
      </template>
    </template>

    <NameDialog
      v-if="renaming && detail" :title="t('tagLists.renameList')" :confirm-label="t('common.save')"
      :initial-name="detail.name" :run="rename" @done="renamed" @close="renaming = false"
    />
    <ConfirmModal
      v-if="deleting !== null && detail" variant="danger" :title="t('tagLists.editor.deleteListTitle', { name: detail.name })" :details="deleting"
      :confirm-label="t('tagLists.deleteList')" :loading="deleteBusy" @confirm="confirmDelete" @cancel="deleting = null"
    />
  </div>
</template>

<style scoped>
.back-link { display: inline-flex; align-items: center; gap: 4px; margin-bottom: 12px; padding: 0; border: 0; background: transparent; color: var(--admin-muted); font-size: 13px; cursor: pointer; }
.back-link:hover { color: var(--admin-fg); }
</style>
