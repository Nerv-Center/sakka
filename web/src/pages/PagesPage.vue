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
import DataTable from '@/components/ui/DataTable.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import RowMenu from '@/components/ui/RowMenu.vue'
import TabBar from '@/components/ui/TabBar.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useTableFilters } from '@/composables/useTableFilters'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import { listSidebars, createSidebar } from '@/api/sidebars'
import type { SidebarSummary } from '@/api/sidebars'
import { getPageEditorCatalog } from '@/api/page-editor'
import pageMessages from '@/i18n/locales/page-editor.en.json'
import navigationMessages from '@/i18n/locales/navigation.en.json'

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
const scope = ref('')
const scopeNames = computed(() => new Map(spaces.value.map(s => [s.slug, s.name])))
const spaceOptions = computed(() => {
  const slugs = new Set([...scopeNames.value.keys(), ...pages.value.flatMap(p => p.space ? [p.space] : [])])
  return [{ value: '', label: navText('allSpaces') }, { value: '__none__', label: navText('noSpace') },
    ...Array.from(slugs, slug => ({ value: slug, label: scopeNames.value.get(slug) || slug }))]
})
const tabs = computed(() => [
  { id: 'pages', label: t('pages.pagesPage.title'), count: loaded.value ? pages.value.length : undefined, domId: 'pages-tab', controls: 'pages-list' },
  { id: 'sidebars', label: pageText('sharedSidebars'), count: loaded.value ? sidebars.value.length : undefined, domId: 'sidebars-tab', testId: 'sidebars-tab', controls: 'pages-list' },
])
// No count until the lists have loaded: 0 while loading or after a failure would be wrong.
const headerCount = computed(() => {
  if (!loaded.value) return undefined
  return listTab.value === 'pages'
    ? navText('pagesCount', { n: pages.value.length }) : navText('sidebarsCount', { n: sidebars.value.length })
})

// The sidebars list searches and shows the target slugs as one string.
interface SidebarRow extends SidebarSummary { used_on: string; status: string }
const sidebarItems = computed<SidebarRow[]>(() => sidebars.value.map(s => ({
  ...s,
  used_on: s.targets.map(target => target.slug).join(', '),
  status: pageText(s.published_revision == null ? 'unpublished' : s.published_revision === s.revision ? 'published' : 'saved'),
})))
const pageSpaces = computed(() => new Map(pages.value.map(p => [p.slug, p.space])))

const { filtered: scopedPages, activeCount: pageFilterCount } = useTableFilters<PageSummary, [string]>(pages, [{
  key: 'space',
  value: scope,
  predicate: (p, v) => !v || (v === '__none__' ? !p.space : p.space === v),
}])
const { filtered: scopedSidebars, activeCount: sidebarFilterCount } = useTableFilters<SidebarRow, [string]>(sidebarItems, [{
  key: 'space',
  value: scope,
  predicate: (s, v) => {
    if (!v) return true
    const spaces = s.targets.map(target => target.kind === 'space' ? target.slug : pageSpaces.value.get(target.slug)).filter(Boolean)
    return v === '__none__' ? !spaces.length : spaces.includes(v)
  },
}])

const pageColumns: ColumnDef[] = [
  { key: 'title', label: pageText('title'), sortable: true },
  { key: 'space', label: pageText('space'), sortable: false },
  { key: 'mode', label: navText('mode'), sortable: true },
  { key: 'in_nav', label: navText('inNavigation'), sortable: false },
  { key: '_actions', label: '', sortable: false },
]
const sidebarColumns: ColumnDef[] = [
  { key: 'title', label: pageText('title'), sortable: true },
  { key: 'used_on', label: pageText('usedOn'), sortable: true },
  { key: 'status', label: navText('status'), sortable: true },
]
const pageTable = useDataTable<PageSummary>({
  rows: scopedPages, columns: pageColumns, keyFn: p => p.slug,
  searchFields: ['title', 'slug'], defaultSort: { column: 'title', direction: 'asc' }, pageSize: 25,
})
const sidebarTable = useDataTable<SidebarRow>({
  rows: scopedSidebars, columns: sidebarColumns, keyFn: s => s.slug,
  searchFields: ['title', 'slug', 'used_on'], defaultSort: { column: 'title', direction: 'asc' }, pageSize: 25,
})
watch([scope, pageTable.search, sidebarTable.search], () => { pageTable.page.value = 0; sidebarTable.page.value = 0 })

const spaceLabel = (p: PageSummary) => p.space ? scopeNames.value.get(p.space) || p.space : navText('noSpace')
const modeLabel = (p: PageSummary) => {
  const known = { block: 'modeBlock', code: 'modeCode', sections: 'modeSections' } as const
  return p.mode in known ? navText(known[p.mode as keyof typeof known]) : p.mode
}
const pageMenuItems = computed(() => [
  { id: 'open', label: navText('open'), icon: 'i-carbon-launch' },
  { id: 'delete', label: t('pages.pagesPage.deletePage'), icon: 'i-carbon-trash-can', danger: true },
])
function handlePageMenu(item: PageSummary, id: string) {
  if (id === 'open') void router.push(`/pages/${item.slug}`)
  else if (id === 'delete') askDelete(item)
}
function clearFilters() { pageTable.search.value = ''; sidebarTable.search.value = ''; scope.value = '' }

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

const templateOptions = computed(() => templates.value.map(tmpl => ({ value: tmpl.id, label: tmpl.name })))
const sidebarThemeOptions = computed(() => sidebarThemes.value.map(theme => ({ value: theme.slug, label: theme.name })))
const canCreate = computed(() => newSlug.value.trim() && newTitle.value.trim())
</script>

<template>
  <PageHeader :title="t('pages.pagesPage.title')" :count="headerCount">
    <template #actions>
      <button class="btn-primary text-xs" @click="listTab === 'pages' ? openNewModal() : openSidebarModal()">
        <span class="i-carbon-add mr-1" />{{ listTab === 'pages' ? t('pages.pagesPage.newPage') : pageText('newSidebar') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-4 sm:p-8">
    <TabBar :model-value="listTab" @update:model-value="id => listTab = id === 'sidebars' ? 'sidebars' : 'pages'" :tabs="tabs" :label="t('pages.pagesPage.title')" class="mb-4" />
    <LoadingPlaceholder v-if="loading" />
    <template v-else>
      <ErrorBanner v-if="error" :message="error" />
      <button v-if="error" class="btn-secondary my-3" data-testid="retry-pages" @click="load">{{ navText('retry') }}</button>
      <div v-if="loaded" id="pages-list" role="tabpanel" :aria-labelledby="listTab === 'pages' ? 'pages-tab' : 'sidebars-tab'">
        <DataTable
          v-if="listTab === 'pages'"
          :rows="pageTable.rows.value"
          :columns="pageTable.visibleColumns.value"
          :sort="pageTable.sort.value"
          :page="pageTable.page.value"
          :total-pages="pageTable.totalPages.value"
          :has-next="pageTable.hasNext.value"
          :has-prev="pageTable.hasPrev.value"
          :total-count="pageTable.filtered.value.length"
          :key-fn="p => p.slug"
          @sort="pageTable.toggleSort"
          @next-page="pageTable.nextPage"
          @prev-page="pageTable.prevPage"
        >
          <template #toolbar>
            <DataTableToolbar v-model:search="pageTable.search.value" :active-filter-count="pageFilterCount" :expanded-placeholder="navText('searchPages')">
              <template #filters>
                <OptionSelect v-model="scope" :options="spaceOptions" :placeholder="navText('filterSpace')" :aria-label="navText('filterSpace')" icon="i-carbon-folder" :clearable="false" />
              </template>
            </DataTableToolbar>
          </template>

          <template #row="{ row }">
            <td class="px-4 py-2.5 max-w-0 w-full">
              <router-link :to="`/pages/${row.slug}`" class="font-medium text-admin-fg no-underline hover:text-admin-accent block truncate">{{ row.title }}</router-link>
              <div class="text-[11px] text-admin-muted font-mono truncate">/{{ row.slug }}</div>
            </td>
            <td class="px-4 py-2.5 text-xs">{{ spaceLabel(row) }}</td>
            <td class="px-4 py-2.5 text-xs">{{ modeLabel(row) }}</td>
            <td class="px-4 py-2.5 text-xs">
              <template v-if="row.in_nav">{{ navText('yes') }}</template>
              <span v-else class="text-admin-muted">{{ navText('no') }}</span>
            </td>
            <td class="px-4 py-2.5 text-right">
              <RowMenu :label="t('common.actions')" :items="pageMenuItems" @select="id => handlePageMenu(row, id)" />
            </td>
          </template>

          <template #card="{ row }">
            <div class="flex items-center justify-between gap-2 mb-2">
              <div class="min-w-0">
                <router-link :to="`/pages/${row.slug}`" class="block font-medium text-sm text-admin-fg no-underline truncate">{{ row.title }}</router-link>
                <span class="block text-[11px] text-admin-muted font-mono truncate">/{{ row.slug }}</span>
              </div>
              <RowMenu :label="t('common.actions')" :items="pageMenuItems" @select="id => handlePageMenu(row, id)" />
            </div>
            <div class="data-card-field">
              <span class="data-card-label">{{ pageText('space') }}</span>
              <span class="data-card-value">{{ spaceLabel(row) }}</span>
            </div>
            <div class="data-card-field">
              <span class="data-card-label">{{ navText('mode') }}</span>
              <span class="data-card-value">{{ modeLabel(row) }}</span>
            </div>
            <div class="data-card-field">
              <span class="data-card-label">{{ navText('inNavigation') }}</span>
              <span class="data-card-value">{{ row.in_nav ? navText('yes') : navText('no') }}</span>
            </div>
          </template>

          <template #empty>
            <EmptyState icon="i-carbon-document-blank" compact>
              <template v-if="pageTable.search.value || scope">{{ navText('noPagesFound') }}</template>
              <template v-else>{{ t('pages.pagesPage.empty') }}</template>
              <button v-if="pageTable.search.value || scope" class="btn-secondary" data-testid="clear-page-search" @click="clearFilters">{{ navText('clearSearch') }}</button>
            </EmptyState>
          </template>
        </DataTable>

        <DataTable
          v-else
          :rows="sidebarTable.rows.value"
          :columns="sidebarTable.visibleColumns.value"
          :sort="sidebarTable.sort.value"
          :page="sidebarTable.page.value"
          :total-pages="sidebarTable.totalPages.value"
          :has-next="sidebarTable.hasNext.value"
          :has-prev="sidebarTable.hasPrev.value"
          :total-count="sidebarTable.filtered.value.length"
          :key-fn="s => s.slug"
          @sort="sidebarTable.toggleSort"
          @next-page="sidebarTable.nextPage"
          @prev-page="sidebarTable.prevPage"
        >
          <template #toolbar>
            <DataTableToolbar v-model:search="sidebarTable.search.value" :active-filter-count="sidebarFilterCount" :expanded-placeholder="navText('searchSidebars')">
              <template #filters>
                <OptionSelect v-model="scope" :options="spaceOptions" :placeholder="navText('filterSpace')" :aria-label="navText('filterSpace')" icon="i-carbon-folder" :clearable="false" />
              </template>
            </DataTableToolbar>
          </template>

          <template #row="{ row }">
            <td class="px-4 py-2.5 max-w-0 w-full">
              <router-link :to="`/admin/sidebars/${row.slug}`" class="font-medium text-admin-fg no-underline hover:text-admin-accent block truncate">{{ row.title }}</router-link>
            </td>
            <td class="px-4 py-2.5 text-xs">{{ row.used_on || pageText('notAssigned') }}</td>
            <td class="px-4 py-2.5 text-xs"><Badge variant="gray" size="sm">{{ row.status }}</Badge></td>
          </template>

          <template #card="{ row }">
            <router-link :to="`/admin/sidebars/${row.slug}`" class="block font-medium text-sm text-admin-fg no-underline truncate mb-2">{{ row.title }}</router-link>
            <div class="data-card-field">
              <span class="data-card-label">{{ pageText('usedOn') }}</span>
              <span class="data-card-value">{{ row.used_on || pageText('notAssigned') }}</span>
            </div>
            <div class="data-card-field">
              <span class="data-card-label">{{ navText('status') }}</span>
              <span class="data-card-value">{{ row.status }}</span>
            </div>
          </template>

          <template #empty>
            <EmptyState icon="i-carbon-document-blank" compact>
              <template v-if="sidebarTable.search.value || scope">{{ navText('noSidebarsFound') }}</template>
              <template v-else>{{ pageText('noSidebars') }}</template>
              <button v-if="sidebarTable.search.value || scope" class="btn-secondary" data-testid="clear-page-search" @click="clearFilters">{{ navText('clearSearch') }}</button>
            </EmptyState>
          </template>
        </DataTable>
      </div>
    </template>
  </div>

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
        <OptionSelect v-model="newTemplate" :options="templateOptions" :placeholder="t('pages.pagesPage.newPageModal.labelTemplate')" :aria-label="t('pages.pagesPage.newPageModal.labelTemplate')" :clearable="false" />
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
      <div class="sidebar-field"><span>{{ pageText('theme') }}</span><OptionSelect v-model="sidebarTheme" :options="sidebarThemeOptions" :placeholder="pageText('theme')" :aria-label="pageText('theme')" :clearable="false" /></div></div>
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
.sidebar-field { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
.sidebar-field :deep(.select-trigger) { width: 100%; }
</style>
