<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import type { SpaceInfo } from '@/api/types'
import type { PageTemplate, SpacePageList } from '@/api/generated'
import { listSpacePages, getSpacePageTemplates, createSpacePage, deleteSpacePage } from '@/api/space-pages'
import { isForbidden } from '@/api/http-error'
import { toErrorMessage } from '@/utils/error'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import ListPagination from '@/components/ui/ListPagination.vue'
import ItemRow from '@/components/ui/ItemRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import Badge from '@/components/ui/Badge.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const props = defineProps<{ scope: SpaceInfo; canCustomize: boolean }>()
const emit = defineEmits<{ 'permission-denied': [] }>()
const { t } = usePageEditorI18n()
const router = useRouter()
const query = ref(''), status = ref<'' | 'draft' | 'published' | 'changes'>(''), page = ref(1)
const result = ref<SpacePageList>({ items: [], total: 0 })
const loading = ref(false), loaded = ref(false), error = ref('')
let sequence = 0, controller: AbortController | undefined, timer: ReturnType<typeof setTimeout> | undefined
let resettingPage = false
function failure(value: unknown, fallback: string) {
  if (isForbidden(value)) emit('permission-denied')
  return toErrorMessage(value, fallback)
}
async function load() {
  controller?.abort(); controller = new AbortController()
  const current = ++sequence
  loading.value = true; error.value = ''
  try {
    const response = await listSpacePages(props.scope.slug, { q: query.value, status: status.value || undefined, offset: (page.value - 1) * 25, limit: 25 }, controller.signal)
    if (current !== sequence) return
    const last = Math.max(1, Math.ceil(response.total / 25))
    if (page.value > last) { page.value = last; return }
    result.value = response; loaded.value = true
  } catch (e) { if (current === sequence && !controller.signal.aborted) error.value = failure(e, t('pagesLoadFailed')) }
  finally { if (current === sequence) loading.value = false }
}
watch([query, status], () => {
  controller?.abort(); sequence++; clearTimeout(timer)
  resettingPage = true; page.value = 1; resettingPage = false
  timer = setTimeout(() => { void load() }, 200)
})
watch(page, () => { if (!resettingPage) { clearTimeout(timer); void load() } }, { flush: 'sync' })
watch(() => [props.scope.slug, props.canCustomize], () => {
  controller?.abort(); sequence++; clearTimeout(timer)
  if (props.canCustomize && props.scope.space_type === 'blog') void load()
}, { immediate: true })
onUnmounted(() => { controller?.abort(); sequence++; clearTimeout(timer) })
const base = computed(() => `/blogs/${props.scope.slug}/`)
const editorPath = (key: string) => `/s/${encodeURIComponent(props.scope.slug)}/pages/${encodeURIComponent(key)}`
const newOpen = ref(false), creating = ref(false), modalError = ref('')
const templates = ref<PageTemplate[]>([]), templatesLoading = ref(false)
const title = ref(''), slug = ref(''), template = ref('blank-sections'), slugEdited = ref(false)
const copyFrom = ref<string | undefined>()
watch(title, value => { if (!slugEdited.value) slug.value = value.trim().toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') })
async function openNew() {
  copyFrom.value = undefined
  newOpen.value = true; title.value = ''; slug.value = ''; slugEdited.value = false; modalError.value = ''; template.value = 'blank-sections'
  await loadTemplates()
}
function duplicate() {
  if (!actions.value) return
  copyFrom.value = actions.value.key; title.value = actions.value.title; slug.value = `${actions.value.slug}-copy`; slugEdited.value = true
  actions.value = null; modalError.value = ''; newOpen.value = true
}
async function loadTemplates() {
  templatesLoading.value = true; modalError.value = ''
  try { templates.value = await getSpacePageTemplates(props.scope.slug) }
  catch (e) { modalError.value = failure(e, t('catalogFailed')) }
  finally { templatesLoading.value = false }
}
async function create() {
  if (creating.value || !props.canCustomize) return
  creating.value = true; modalError.value = ''
  try {
    const created = await createSpacePage(props.scope.slug, { title: title.value.trim(), slug: slug.value.trim(), ...(copyFrom.value ? { copy_from: copyFrom.value } : { template: template.value }) })
    newOpen.value = false; await router.push(editorPath(created.key))
  } catch (e) { modalError.value = failure(e, t('pageCreateFailed')) }
  finally { creating.value = false }
}
const actions = ref<SpacePageList['items'][number] | null>(null), deleting = ref(false), confirmDelete = ref(false)
async function remove() {
  if (!actions.value || !props.canCustomize) return
  deleting.value = true; error.value = ''
  try { await deleteSpacePage(props.scope.slug, actions.value.key); confirmDelete.value = false; actions.value = null; await load() }
  catch (e) { error.value = failure(e, t('pageDeleteFailed')); confirmDelete.value = false; actions.value = null }
  finally { deleting.value = false }
}
</script>

<template>
  <EmptyState v-if="scope.space_type !== 'blog'" icon="i-carbon-document-blank">{{ t('blogPagesOnly') }}</EmptyState>
  <EmptyState v-else-if="!canCustomize" icon="i-carbon-locked">{{ t('customizationDenied') }}</EmptyState>
  <div v-else class="owned-pages">
    <PageHeader :title="t('pages')" :count="loaded ? result.total : undefined"><template #actions><button class="btn-primary" data-testid="new-space-page" @click="openNew"><span class="i-carbon-add" aria-hidden="true" />{{ t('newPage') }}</button></template></PageHeader>
    <div class="list-content">
      <div class="filters"><FilterBar v-model:search="query" :placeholder="t('searchPages')" expandable="never" search-class="w-full" class="search" />
        <select v-model="status" class="input-base" :aria-label="t('pageStatus')"><option value="">{{ t('allStatuses') }}</option><option value="draft">{{ t('draft') }}</option><option value="published">{{ t('published') }}</option><option value="changes">{{ t('unpublishedChanges') }}</option></select></div>
      <div class="rows" :aria-busy="loading">
        <LoadingPlaceholder v-if="loading" />
        <template v-else-if="error"><ErrorBanner :message="error" /><button class="btn-secondary" @click="load">{{ t('retry') }}</button></template>
        <SectionCard v-else-if="loaded && !result.total" divided><EmptyState icon="i-carbon-document-blank"><p>{{ t(query || status ? 'noPagesFound' : 'noSpacePages') }}</p><button v-if="query || status" class="btn-secondary" @click="query = ''; status = ''">{{ t('clearSearch') }}</button><button v-else class="btn-primary" @click="openNew">{{ t('newPage') }}</button></EmptyState></SectionCard>
        <SectionCard v-else-if="loaded" divided :aria-label="t('pages')"><ItemRow v-for="item in result.items" :key="item.key">
          <RouterLink :to="editorPath(item.key)" class="page-link"><span class="i-carbon-document text-admin-muted" aria-hidden="true" /><span class="page-copy"><strong>{{ item.title }}</strong><span>{{ base }}{{ item.slug }}/</span></span>
            <Badge :variant="item.status === 'changes' ? 'warning' : item.status === 'published' ? 'published' : 'draft'" size="sm">{{ t(item.status === 'published' ? 'published' : item.status === 'changes' ? 'unpublishedChanges' : 'draft') }}</Badge></RouterLink>
          <button class="icon-btn row-actions" :aria-label="t('pageActionsFor', { title: item.title })" aria-haspopup="dialog" @click="actions = item"><span class="i-carbon-overflow-menu-horizontal" aria-hidden="true" /></button>
        </ItemRow></SectionCard>
      </div>
      <ListPagination v-if="loaded && !loading && !error && result.total" v-model:page="page" :total="result.total" :page-size="25" :label="t('pages')" />
    </div>
    <BaseModal v-if="newOpen" :title="t('newPage')" width="480px" :dismissible="!creating" @close="newOpen = false">
      <form id="new-space-page" class="new-form" @submit.prevent="create">
        <label>{{ t('title') }}<input v-model="title" class="input-base" maxlength="256" required autofocus :disabled="creating"></label>
        <label>{{ t('urlPath') }}<span class="url-input"><span>{{ base }}</span><input v-model="slug" class="input-base" maxlength="128" required pattern="[A-Za-z0-9_\-]+" :disabled="creating" @input="slugEdited = true"></span></label>
        <label v-if="!copyFrom">{{ t('startWith') }}<select v-model="template" class="input-base" :disabled="templatesLoading || creating"><option v-for="entry in templates" :key="entry.id" :value="entry.id">{{ entry.name }}</option></select></label>
        <ErrorBanner v-if="modalError" :message="modalError" /><button v-if="!copyFrom && !templates.length && !templatesLoading" type="button" class="btn-secondary" @click="loadTemplates">{{ t('retry') }}</button>
      </form>
      <template #footer><button class="btn-secondary" :disabled="creating" @click="newOpen = false">{{ t('cancel') }}</button><button class="btn-primary" form="new-space-page" type="submit" :disabled="creating || (!copyFrom && (templatesLoading || !templates.length)) || !title.trim() || !slug.trim()">{{ t(creating ? 'creating' : 'createPage') }}</button></template>
    </BaseModal>
    <BaseModal v-if="actions && !confirmDelete" :title="t('pageActions')" @close="actions = null"><div class="page-actions"><RouterLink class="btn-secondary" :to="editorPath(actions.key)">{{ t('edit') }}</RouterLink><button class="btn-secondary" @click="duplicate">{{ t('duplicate') }}</button><button class="btn-danger" @click="confirmDelete = true">{{ t('deletePage') }}</button></div></BaseModal>
    <ConfirmModal v-if="actions && confirmDelete" :title="t('deletePage')" :message="t('deletePageQuestion', { title: actions.title })" :loading="deleting" :confirm-label="t('deletePage')" @confirm="remove" @cancel="confirmDelete = false" />
  </div>
</template>

<style scoped>
.owned-pages { display: flex; flex-direction: column; min-height: 0; height: 100%; container: owned-pages / inline-size; }
.list-content { padding: 24px 28px; display: flex; flex-direction: column; gap: 16px; min-height: 0; flex: 1; }.rows { overflow: auto; min-height: 0; flex: 1; }
.filters { display: flex; gap: 12px; flex-wrap: wrap; }.search { flex: 1; min-width: 180px; }.filters select { max-width: 100%; }
.page-link { display: flex; align-items: center; gap: 12px; flex: 1; min-width: 0; color: var(--admin-fg); text-decoration: none; padding: 6px 0; }.page-link:hover strong { color: var(--admin-accent); }.page-copy { display: flex; flex-direction: column; gap: 5px; min-width: 0; flex: 1; font-size: 13px; }.page-copy strong { font-weight: 500; overflow-wrap: anywhere; }.page-copy > span { font-size: 12px; color: var(--admin-muted); overflow-wrap: anywhere; }.row-actions { flex-shrink: 0; }
.new-form { display: flex; flex-direction: column; gap: 18px; padding: 20px; }.new-form label { display: flex; flex-direction: column; gap: 7px; font-size: 13px; }.url-input { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; color: var(--admin-muted); overflow-wrap: anywhere; }.url-input input { flex: 1; min-width: 90px; }.page-actions { padding: 16px 20px; display: flex; flex-direction: column; gap: 12px; }
:is(a,button,input,select):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container owned-pages (max-width: 600px) { .list-content { padding: 16px; }.page-link { flex-wrap: wrap; }.page-copy { flex-basis: calc(100% - 32px); }.page-link :deep(.badge) { margin-left: 28px; }.row-actions { min-height: 44px; min-width: 44px; }.filters select { min-height: 44px; width: 100%; } }
@media (max-width: 600px) { .new-form :is(input,select) { font-size: 16px; min-height: 44px; } }
</style>
