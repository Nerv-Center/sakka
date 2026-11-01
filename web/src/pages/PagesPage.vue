<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listPages, listSpaces, listPageTemplates, createPage, deletePage, triggerBuild } from '@/api/client'
import type { PageSummary, PageTemplate, SpaceInfo } from '@/api/types'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { toErrorMessage } from '@/utils/error'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ItemRow from '@/components/ui/ItemRow.vue'
import { listSidebars, createSidebar } from '@/api/sidebars'
import type { SidebarSummary } from '@/api/sidebars'
import { getPageEditorCatalog } from '@/api/page-editor'
import pageMessages from '@/i18n/locales/page-editor.en.json'
import navigationMessages from '@/i18n/locales/navigation.en.json'
import FilterBar from '@/components/ui/FilterBar.vue'
import ListPagination from '@/components/ui/ListPagination.vue'
import SearchPalette from '@/kanri/SearchPalette.vue'
import type { ShellSearchItem } from '@/kanri/shell-search'

const router = useRouter()
const { t } = useI18n()
const { t: pageText } = useI18n<{ message: typeof pageMessages & typeof navigationMessages }, 'en'>({
  useScope: 'local', messages: { en: { ...pageMessages, ...navigationMessages } },
})
const navText = pageText
const sidebars = ref<SidebarSummary[]>([])
const sidebarModal = ref(false)
const sidebarTitle = ref('')
const sidebarTheme = ref('')
const sidebarThemes = ref<{ slug: string; name: string }[]>([])
const sidebarCreating = ref(false)
async function openSidebarModal() {
  try { sidebarThemes.value = (await getPageEditorCatalog()).themes; sidebarTheme.value = sidebarThemes.value[0]?.slug ?? ''; sidebarTitle.value = ''; sidebarModal.value = true }
  catch (e) { error.value = toErrorMessage(e, 'Could not load themes. Reload the page to try again.') }
}
async function addSidebar() {
  sidebarCreating.value = true
  try { const sidebar = await createSidebar(sidebarTitle.value.trim(), sidebarTheme.value); sidebarModal.value = false; await router.push(`/admin/sidebars/${sidebar.slug}`) }
  catch (e) { error.value = toErrorMessage(e, 'Could not create sidebar. Try again.') }
  finally { sidebarCreating.value = false }
}
const error = ref('')
const pages = ref<PageSummary[]>([])
const templates = ref<PageTemplate[]>([])
const showNewModal = ref(false)
const newSlug = ref('')
const newTitle = ref('')
const newTemplate = ref('')
const creating = ref(false)

const loading = ref(true)
const loaded = ref(false)
const spaces = ref<SpaceInfo[]>([])
async function load() {
  loading.value = true; error.value = ''
  try {
    const [pageRows, sidebarRows, spaceRows] = await Promise.all([listPages(), listSidebars(), listSpaces()])
    pages.value = pageRows; sidebars.value = sidebarRows; spaces.value = spaceRows; loaded.value = true
  } catch (e) { error.value = toErrorMessage(e, 'Could not load pages. Reload the page to try again.') }
  finally { loading.value = false }
}
onMounted(load)

const listTab = ref<'pages' | 'sidebars'>('pages')
const query = ref('')
const scope = ref('')
const page = ref(1)
const rowsElement = ref<HTMLElement | null>(null)
const pickerOpen = ref(false)
const scopeNames = computed(() => new Map(spaces.value.map(s => [s.slug, s.name])))
const scopeLabel = computed(() => scope.value === '__none__' ? navText('noSpace') : scopeNames.value.get(scope.value) || scope.value || navText('allSpaces'))
const spaceItems = computed<ShellSearchItem[]>(() => {
  const slugs = new Set([...scopeNames.value.keys(), ...pages.value.flatMap(p => p.space ? [p.space] : [])])
  const choices = [{ slug: '', name: navText('allSpaces') }, { slug: '__none__', name: navText('noSpace') },
    ...Array.from(slugs, slug => ({ slug, name: scopeNames.value.get(slug) || slug }))]
  return choices.map(({ slug, name }) => ({ id: slug, label: name, location: slug === '__none__' ? '' : slug, kind: 'space', path: slug, scope: slug }))
})
const filterContext = { level: 'global', domain: 'manage', view: 'pages', group: 'across spaces' } as const
function selectSpace(slug: string) { scope.value = slug; pickerOpen.value = false }
function clearSearch() { query.value = ''; scope.value = '' }
const needle = computed(() => query.value.trim().toLocaleLowerCase())
const filteredPages = computed(() => pages.value.filter(p =>
  (!scope.value || (scope.value === '__none__' ? !p.space : p.space === scope.value))
  && [p.title, p.slug].some(value => value.toLocaleLowerCase().includes(needle.value))))
const pageSpaces = computed(() => new Map(pages.value.map(p => [p.slug, p.space])))
const filteredSidebars = computed(() => sidebars.value.filter(s => {
  const targets = s.targets.map(target => target.kind === 'space' ? target.slug : pageSpaces.value.get(target.slug)).filter(Boolean)
  return (!scope.value || (scope.value === '__none__' ? !targets.length : targets.includes(scope.value)))
    && [s.title, s.slug, ...s.targets.map(target => target.slug)].some(value => value.toLocaleLowerCase().includes(needle.value))
}))
const total = computed(() => listTab.value === 'pages' ? filteredPages.value.length : filteredSidebars.value.length)
const pageRows = computed(() => filteredPages.value.slice((page.value - 1) * 25, page.value * 25))
const sidebarRows = computed(() => filteredSidebars.value.slice((page.value - 1) * 25, page.value * 25))
watch([query, scope, listTab], () => { page.value = 1 })
watch(total, count => { page.value = Math.min(page.value, Math.max(1, Math.ceil(count / 25))) })
watch([page, query, scope, listTab], () => { rowsElement.value?.scrollTo({ top: 0 }) }, { flush: 'post' })

async function openNewModal() {
  if (templates.value.length === 0) {
    templates.value = await listPageTemplates()
  }
  newSlug.value = ''
  newTitle.value = ''
  newTemplate.value = templates.value[0]?.id || 'blank-block'
  showNewModal.value = true
}

async function doCreate() {
  if (!newSlug.value.trim() || !newTitle.value.trim()) return
  creating.value = true
  try {
    const result = await createPage({
      slug: newSlug.value.trim(),
      title: newTitle.value.trim(),
      template: newTemplate.value,
    })
    showNewModal.value = false
    router.push(`/pages/${result.slug}`)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not create page. Try again.')
  } finally {
    creating.value = false
  }
}

const deleteAction = useConfirmAction<PageSummary>()

function askDelete(page: PageSummary) {
  deleteAction.request(page)
}

async function executeDelete() {
  await deleteAction.execute(async (page) => {
    await deletePage(page.slug)
    await triggerBuild()
    pages.value = pages.value.filter(p => p.slug !== page.slug)
  })
}

const canCreate = computed(() => newSlug.value.trim() && newTitle.value.trim())
</script>

<template>
  <PageHeader :title="t('pages.pagesPage.title')">
    <template #actions>
      <button class="btn-primary text-xs" @click="listTab === 'pages' ? openNewModal() : openSidebarModal()">
        <span class="i-carbon-add mr-1" />{{ listTab === 'pages' ? t('pages.pagesPage.newPage') : pageText('newSidebar') }}
      </button>
    </template>
  </PageHeader>

  <div class="pages-content">
    <div class="pages-tabs" role="tablist" :aria-label="t('pages.pagesPage.title')">
      <button id="pages-tab" type="button" role="tab" :aria-selected="listTab === 'pages'" aria-controls="pages-list" :tabindex="listTab === 'pages' ? 0 : -1" @click="listTab = 'pages'" @keydown.left.right.prevent="listTab = 'sidebars'; $nextTick(() => ($refs.sidebarTab as HTMLButtonElement).focus())" ref="pageTab">{{ t('pages.pagesPage.title') }} <span v-if="loaded">{{ pages.length }}</span></button>
      <button id="sidebars-tab" type="button" role="tab" data-testid="sidebars-tab" :aria-selected="listTab === 'sidebars'" aria-controls="pages-list" :tabindex="listTab === 'sidebars' ? 0 : -1" @click="listTab = 'sidebars'" @keydown.left.right.prevent="listTab = 'pages'; $nextTick(() => ($refs.pageTab as HTMLButtonElement).focus())" ref="sidebarTab">{{ pageText('sharedSidebars') }} <span v-if="loaded">{{ sidebars.length }}</span></button>
    </div>
    <div class="pages-filters">
      <FilterBar v-model:search="query" :placeholder="navText(listTab === 'pages' ? 'searchPages' : 'searchSidebars')" expandable="never" search-class="w-full" class="pages-search" />
      <button class="btn-secondary pages-space-filter" data-testid="page-space-filter" :disabled="!loaded" :aria-label="`${navText('filterSpace')}: ${scopeLabel}`" :aria-expanded="pickerOpen" aria-haspopup="dialog" @click="pickerOpen = true"><span>{{ scopeLabel }}</span><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
    </div>
    <div id="pages-list" ref="rowsElement" class="pages-rows" role="tabpanel" :aria-labelledby="listTab === 'pages' ? 'pages-tab' : 'sidebars-tab'" tabindex="0">
      <LoadingPlaceholder v-if="loading" />
      <template v-else>
        <ErrorBanner v-if="error" :message="error" />
        <button v-if="error" class="btn-secondary my-3" data-testid="retry-pages" @click="load">{{ navText('retry') }}</button>
        <template v-if="loaded">
          <SectionCard v-if="!total" divided>
            <EmptyState icon="i-carbon-document-blank" compact>
              <template v-if="query || scope">{{ navText(listTab === 'pages' ? 'noPagesFound' : 'noSidebarsFound') }}</template>
              <template v-else>{{ listTab === 'pages' ? t('pages.pagesPage.empty') : pageText('noSidebars') }}</template>
              <button v-if="query || scope" class="btn-secondary" data-testid="clear-page-search" @click="clearSearch">{{ navText('clearSearch') }}</button>
            </EmptyState>
          </SectionCard>
          <SectionCard v-else-if="listTab === 'pages'" :aria-label="t('pages.pagesPage.title')" divided>
            <ItemRow v-for="item in pageRows" :key="item.slug">
              <router-link :to="`/pages/${item.slug}`" class="page-list-link">
                <span class="i-carbon-document text-admin-muted text-lg shrink-0" aria-hidden="true" />
                <span class="page-list-copy"><span class="page-list-title">{{ item.title }}</span><span class="page-list-sub">/{{ item.slug }}</span></span>
                <span class="page-list-meta"><span class="page-list-space">{{ item.space ? scopeNames.get(item.space) || item.space : navText('noSpace') }}</span><Badge v-if="item.in_nav" variant="info" size="sm">nav</Badge><Badge variant="gray" size="sm">{{ item.mode }}</Badge></span>
              </router-link>
              <button type="button" class="icon-btn page-delete shrink-0 hover:text-admin-danger!" :aria-label="`${t('pages.pagesPage.deletePage')}: ${item.title}`" :title="`${t('pages.pagesPage.deletePage')}: ${item.title}`" @click="askDelete(item)"><span class="i-carbon-trash-can text-sm" aria-hidden="true" /></button>
            </ItemRow>
          </SectionCard>
          <SectionCard v-else :aria-label="pageText('sharedSidebars')" divided>
            <ItemRow v-for="sidebar in sidebarRows" :key="sidebar.slug">
              <router-link :to="`/admin/sidebars/${sidebar.slug}`" class="page-list-link">
                <span class="i-carbon-side-panel-open text-admin-muted text-lg shrink-0" aria-hidden="true" />
                <span class="page-list-copy"><span class="page-list-title">{{ sidebar.title }}</span><span class="page-list-sub">{{ pageText('usedOn') }}: {{ sidebar.targets.map(target => target.slug).join(', ') || pageText('notAssigned') }}</span></span>
                <Badge variant="gray" size="sm">{{ pageText(sidebar.published_revision == null ? 'unpublished' : sidebar.published_revision === sidebar.revision ? 'published' : 'saved') }}</Badge>
              </router-link>
            </ItemRow>
          </SectionCard>
        </template>
      </template>
    </div>
    <ListPagination v-if="loaded && !loading && total" v-model:page="page" :total="total" :page-size="25" :label="navText(listTab)" class="pages-pagination" />
  </div>
  <SearchPalette v-if="pickerOpen" :title="navText('filterSpace')" :items="spaceItems" :context="filterContext" @navigate="selectSpace" @close="pickerOpen = false" />

  <!-- New Page Modal -->
  <BaseModal v-if="showNewModal" :title="t('pages.pagesPage.newPageModal.title')" @close="showNewModal = false">
    <div class="space-y-4">
      <div>
        <label class="block text-xs text-admin-muted mb-1">{{ t('pages.pagesPage.newPageModal.labelTitle') }}</label>
        <input v-model="newTitle" type="text" class="input-base w-full" :placeholder="t('pages.pagesPage.newPageModal.placeholderTitle')" autofocus>
      </div>
      <div>
        <label class="block text-xs text-admin-muted mb-1">{{ t('pages.pagesPage.newPageModal.labelUrlPath') }}</label>
        <div class="flex items-center gap-1">
          <span class="text-admin-muted text-sm">/</span>
          <input v-model="newSlug" type="text" class="input-base flex-1" :placeholder="t('pages.pagesPage.newPageModal.placeholderSlug')">
        </div>
      </div>
      <div>
        <label class="block text-xs text-admin-muted mb-1">{{ t('pages.pagesPage.newPageModal.labelTemplate') }}</label>
        <select v-model="newTemplate" class="input-base w-full">
          <option v-for="tmpl in templates" :key="tmpl.id" :value="tmpl.id">{{ tmpl.name }}</option>
        </select>
      </div>
    </div>
    <template #footer>
      <button class="btn-secondary text-xs" @click="showNewModal = false">{{ t('pages.pagesPage.newPageModal.cancel') }}</button>
      <button class="btn-primary text-xs" :disabled="!canCreate || creating" @click="doCreate">
        {{ creating ? t('pages.pagesPage.newPageModal.creating') : t('pages.pagesPage.newPageModal.create') }}
      </button>
    </template>
  </BaseModal>

  <BaseModal v-if="sidebarModal" :title="pageText('newSidebar')" @close="sidebarModal = false">
    <div class="space-y-4"><label class="sidebar-field">{{ pageText('title') }}<input v-model="sidebarTitle" class="input-base w-full" maxlength="512" autofocus></label>
      <label class="sidebar-field">{{ pageText('theme') }}<select v-model="sidebarTheme" class="input-base w-full"><option v-for="theme in sidebarThemes" :key="theme.slug" :value="theme.slug">{{ theme.name }}</option></select></label></div>
    <template #footer><button type="button" class="btn-secondary" @click="sidebarModal = false">{{ t('pages.pagesPage.newPageModal.cancel') }}</button><button type="button" class="btn-primary" :disabled="sidebarCreating || !sidebarTitle.trim() || !sidebarTheme" @click="addSidebar">{{ t('pages.pagesPage.newPageModal.create') }}</button></template>
  </BaseModal>

  <!-- Delete Confirmation -->
  <ConfirmModal
    v-if="deleteAction.pending.value"
    :title="t('pages.pagesPage.deleteModal.title')"
    :message="t('pages.pagesPage.deleteModal.message', { slug: deleteAction.pending.value?.slug })"
    :confirm-label="t('pages.pagesPage.deleteModal.confirm')"
    variant="danger"
    @confirm="executeDelete"
    @cancel="deleteAction.cancel"
  />
</template>
<style scoped>
.pages-content { display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; padding: 20px 32px; gap: 16px; overflow: hidden; }
.pages-tabs { display: flex; gap: 24px; flex-shrink: 0; border-bottom: 1px solid var(--admin-border); }
.pages-tabs button { display: flex; gap: 7px; align-items: center; padding: 0 0 12px; border: 0; border-bottom: 2px solid transparent; background: transparent; color: var(--admin-muted); font: inherit; font-size: 13px; cursor: pointer; }
.pages-tabs button[aria-selected=true] { color: var(--admin-fg); border-bottom-color: var(--admin-accent); }
.pages-tabs button span { color: var(--admin-muted); font-size: 11px; }
.pages-tabs button:focus-visible, .page-list-link:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.pages-filters { display: flex; gap: 12px; flex-shrink: 0; align-items: center; }
.pages-search { flex: 1; min-width: 0; max-width: 380px; }
.pages-space-filter { display: flex; align-items: center; gap: 8px; max-width: 240px; font-size: 13px; }
.pages-space-filter > span:first-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pages-rows { min-height: 0; overflow: auto; flex: 1; padding: 2px; }
.page-list-link { display: flex; flex: 1; min-width: 0; align-items: center; gap: 12px; min-height: 44px; color: var(--admin-fg); text-decoration: none; border-radius: 6px; }
.page-list-link:hover { color: var(--admin-accent); }
.page-list-copy { flex: 1; min-width: 0; }
.page-list-title { display: block; font-size: 14px; font-weight: 500; overflow-wrap: anywhere; }
.page-list-sub { display: block; margin-top: 3px; font-size: 12px; color: var(--admin-muted); overflow-wrap: anywhere; }
.page-list-meta { display: flex; align-items: center; gap: 8px; }
.page-list-space { max-width: 150px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; color: var(--admin-muted); }
.page-delete { min-width: 36px; min-height: 36px; }
@media(max-width:600px) {
  .pages-content { padding: 16px 12px; }
  .pages-tabs { gap: 18px; }
  .pages-tabs button { font-size: 12px; min-height: 44px; }
  .pages-filters { flex-direction: column; align-items: stretch; gap: 8px; }
  .pages-search { max-width: none; }
  .pages-search :deep(input) { min-height: 44px; font-size: 16px; }
  .pages-space-filter { max-width: none; min-height: 44px; justify-content: space-between; }
  .page-list-link { flex-wrap: wrap; gap: 8px; }
  .page-list-link > span:first-child:not(.page-list-copy) { display: none; }
  .page-list-copy { flex-basis: 100%; }
  .page-list-meta { width: 100%; justify-content: space-between; }
  .page-list-space { max-width: 60%; font-size: 11px; }
  .page-delete { min-width: 44px; min-height: 44px; }
}
.sidebar-field { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
@media(max-width:600px) { .sidebar-field input,.sidebar-field select { font-size: 16px; min-height: 44px; } }
/* On short screens, scroll the controls with the rows instead of collapsing
   the list between two fixed toolbars. */
@media(max-height:600px) {
  .pages-content { display: block; overflow-y: auto; }
  .pages-content > * + * { margin-top: 16px; }
  .pages-rows { overflow: visible; }
}
</style>
