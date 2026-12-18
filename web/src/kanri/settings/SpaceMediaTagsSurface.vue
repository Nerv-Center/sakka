<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import {
  addListToSpace, createSpaceTagList, getAttachmentImpact, listSpaceTagLists, removeListFromSpace,
  type SpaceListRow, type SpaceTagLists,
} from '@/api/tag-lists'
import type { SpaceInfo } from '@/api/types'
import NameDialog from '@/components/tag-lists/NameDialog.vue'
import TagListEditor from '@/components/tag-lists/TagListEditor.vue'
import { listIconClass } from '@/components/tag-lists/list-icons'
import Badge from '@/components/ui/Badge.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import { spaceViewPath } from '@/kanri/shell-nav-map'
import { toErrorMessage } from '@/utils/error'
import { failureText } from '@/components/tag-lists/failure'

/**
 * A space's Media tags page for its admins: the lists the space uses, the lists offered to it, and the editor of a
 * list the space owns. `listKey` is the list the address names; without one the page shows the lists.
 */
const props = defineProps<{ scope: SpaceInfo; listKey?: string }>()
const { t } = useI18n()
const router = useRouter()

const lists = ref<SpaceTagLists | null>(null)
const loading = ref(true)
const error = ref('')

async function load() {
  try {
    lists.value = await listSpaceTagLists(props.scope.slug)
    error.value = ''
  } catch (e) {
    error.value = toErrorMessage(e, t('tagLists.loadFailed'))
  } finally {
    loading.value = false
  }
}
// The lists page loads its data; the editor of one list loads its own.
watch(() => props.listKey, key => { if (!key) load() }, { immediate: true })

const ownerLabel = (row: SpaceListRow) => {
  switch (row.owner.kind) {
    case 'instance': return t('tagLists.space.ownerInstance')
    case 'this_space': return t('tagLists.space.ownerThisSpace')
    case 'space': return row.owner.name
    default: return t('tagLists.space.ownerHidden')
  }
}
const detail = (row: SpaceListRow) => t('tagLists.space.detail', { owner: ownerLabel(row), tags: t('tagLists.tagCount', row.tags) })
const onlyRating = computed(() => (lists.value?.lists ?? []).every(row => row.builtin != null))

const basePath = computed(() => spaceViewPath(props.scope.slug, 'media-tags'))
const open = (id: number) => router.push(`${basePath.value}/${id}`)
const backToLists = () => router.push(basePath.value)

// --- Remove
const removing = ref<{ row: SpaceListRow; details: string[] } | null>(null)
const busy = ref(false)

async function askRemove(row: SpaceListRow) {
  error.value = ''
  try {
    const { media_items: items } = await getAttachmentImpact(props.scope.slug, row.id)
    const space = props.scope.name
    removing.value = {
      row,
      details: [items > 0 ? t('tagLists.space.removeImpact', { space }, items) : t('tagLists.space.removeUnused', { space })],
    }
  } catch (e) {
    error.value = failureText(t, 'tagLists.space.countFailed', e, { name: row.name })
  }
}

async function confirmRemove() {
  if (!removing.value) return
  const { row } = removing.value
  busy.value = true
  try {
    await removeListFromSpace(props.scope.slug, row.id)
    removing.value = null
    await load()
  } catch (e) {
    removing.value = null
    error.value = failureText(t, 'tagLists.space.removeFailed', e, { name: row.name })
  } finally {
    busy.value = false
  }
}

async function add(row: SpaceListRow) {
  error.value = ''
  try {
    await addListToSpace(props.scope.slug, row.id)
    await load()
  } catch (e) {
    error.value = failureText(t, 'tagLists.space.addFailed', e, { name: row.name })
  }
}

// --- New list
const creating = ref(false)
async function create(name: string) {
  return (await createSpaceTagList(props.scope.slug, name)).id
}
async function created(id: unknown) {
  creating.value = false
  await open(Number(id))
}
</script>

<template>
  <div class="flex flex-col h-full min-h-0 min-w-0">
    <PageHeader :title="t('tagLists.nav.mediaTags')">
      <template v-if="!listKey" #actions>
        <button type="button" class="btn-primary flex items-center gap-1.5 shrink-0 whitespace-nowrap" @click="creating = true">
          <span class="i-carbon-add text-sm" aria-hidden="true" />{{ t('tagLists.newList') }}
        </button>
      </template>
    </PageHeader>

    <div class="flex-1 min-h-0 min-w-0 overflow-y-auto p-4 sm:p-8 max-w-5xl">
      <TagListEditor
        v-if="listKey" :space="scope.slug" :list="Number(listKey)" :space-name="scope.name"
        :back-label="t('tagLists.nav.mediaTags')" @back="backToLists" @deleted="backToLists"
      />
      <template v-else>
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
        <LoadingPlaceholder v-if="loading" :text="t('tagLists.loading')" />
        <template v-else-if="lists">
          <section class="mb-8">
            <h2 class="text-sm font-semibold text-admin-fg mb-2">{{ t('tagLists.space.inSpace') }}</h2>
            <ul class="list-rows">
              <li v-for="row in lists.lists" :key="row.id" class="list-row" data-testid="space-list-row">
                <span :class="listIconClass(row.icon)" class="text-lg text-admin-muted shrink-0" aria-hidden="true" />
                <div class="min-w-0 flex-1">
                  <div class="text-sm font-medium text-admin-fg">
                    {{ row.name }}
                    <Badge v-if="row.builtin" variant="gray" size="xs" class="ml-1">{{ t('tagLists.builtIn') }}</Badge>
                  </div>
                  <div class="text-xs text-admin-muted">{{ detail(row) }}</div>
                </div>
                <button v-if="row.owner.kind === 'this_space'" type="button" class="btn-secondary text-xs" :aria-label="t('tagLists.editList', { name: row.name })" @click="open(row.id)">{{ t('common.edit') }}</button>
                <button v-else-if="!row.builtin" type="button" class="btn-secondary text-xs" :aria-label="t('tagLists.removeList', { name: row.name })" @click="askRemove(row)">{{ t('common.remove') }}</button>
              </li>
            </ul>
            <EmptyState v-if="onlyRating" compact :action-label="t('tagLists.newList')" @action="creating = true">{{ t('tagLists.space.emptyLists') }}</EmptyState>
          </section>
          <section>
            <h2 class="text-sm font-semibold text-admin-fg mb-2">{{ t('tagLists.space.offered') }}</h2>
            <ul v-if="lists.offered.length" class="list-rows">
              <li v-for="row in lists.offered" :key="row.id" class="list-row" data-testid="offered-list-row">
                <span :class="listIconClass(row.icon)" class="text-lg text-admin-muted shrink-0" aria-hidden="true" />
                <div class="min-w-0 flex-1">
                  <div class="text-sm font-medium text-admin-fg">{{ row.name }}</div>
                  <div class="text-xs text-admin-muted">{{ detail(row) }}</div>
                </div>
                <button type="button" class="btn-primary text-xs" :aria-label="t('tagLists.addList', { name: row.name })" @click="add(row)">{{ t('common.add') }}</button>
              </li>
            </ul>
            <EmptyState v-else compact>{{ t('tagLists.space.emptyOffered') }}</EmptyState>
          </section>
        </template>
      </template>
    </div>

    <NameDialog
      v-if="creating" :title="t('tagLists.newList')" :confirm-label="t('tagLists.createList')"
      :run="create" @done="created" @close="creating = false"
    />
    <ConfirmModal
      v-if="removing" variant="danger" :title="t('tagLists.space.removeTitle', { name: removing.row.name, space: scope.name })" :details="removing.details"
      :confirm-label="t('tagLists.space.removeAction')" :loading="busy" @confirm="confirmRemove" @cancel="removing = null"
    />
  </div>
</template>

<style scoped>
.list-rows { margin: 0; padding: 0; list-style: none; border: 1px solid var(--admin-border); border-radius: 8px; background: var(--admin-surface); }
.list-row { display: flex; align-items: center; gap: 12px; padding: 10px 16px; }
.list-row + .list-row { border-top: 1px solid var(--admin-border); }
</style>
