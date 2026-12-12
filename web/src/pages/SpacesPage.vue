<script setup lang="ts">
import { ref, computed, watch, nextTick } from 'vue'
import { useRoute, useRouter, RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getSettings, listSpaces, createSpace } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import DataTable from '@/components/ui/DataTable.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import RowMenu from '@/components/ui/RowMenu.vue'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import { useTableFilters } from '@/composables/useTableFilters'
import { useSpacesListI18n } from '@/composables/useSpacesListI18n'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const router = useRouter()
const route = useRoute()
const emit = defineEmits<{ 'space-created': [space: SpaceInfo] }>()
const { t } = useI18n()
const { t: lt } = useSpacesListI18n()

const spaces = ref<SpaceInfo[]>([])
const themes = ref<string[]>([])
const defaultTheme = ref('vanilla-base')

const showNewSpace = computed({
  get: () => route.query.create === 'space',
  set: open => { void router.replace({ query: { ...route.query, create: open ? 'space' : undefined } }) },
})
const nameInput = ref<HTMLInputElement | null>(null)
const newSpaceName = ref('')
const newSpaceTheme = ref('')
const creatingSpace = ref(false)

const error = ref('')

const { loading } = usePageLoad(async () => {
  const [settings, sbs] = await Promise.all([getSettings(), listSpaces()])
  themes.value = settings.themes
  defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  spaces.value = sbs
}, error)

watch([showNewSpace, loading], async ([open, busy]) => {
  if (open && !busy) {
    await nextTick()
    nameInput.value?.focus()
  }
}, { immediate: true })

async function _handleCreateSpace() {
  if (!newSpaceName.value.trim() || creatingSpace.value) return
  creatingSpace.value = true
  error.value = ''
  try {
    const sb = await createSpace({
      name: newSpaceName.value.trim(),
      theme: newSpaceTheme.value || undefined,
    })
    spaces.value.push(sb)
    emit('space-created', sb)
    newSpaceName.value = ''
    newSpaceTheme.value = ''
    showNewSpace.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not create space. Try again.')
  } finally {
    creatingSpace.value = false
  }
}

const themeOptions = computed(() => [
  { name: t('pages.spacesPage.siteDefault', { value: defaultTheme.value }), slug: '' },
  ...themes.value.filter(x => x !== defaultTheme.value).map(x => ({ name: x, slug: x })),
])

// ── Table ───────────────────────────────────────────────────────────────────

const typeFilter = ref('')
const typeOptions = computed(() => [
  { value: 'all', label: lt('typeAll') },
  ...(['blog', 'wiki', 'notes'] as const).map(value => ({ value, label: lt(`types.${value}`) })),
])

const { filtered: filteredSpaces, activeCount: activeFilterCount } = useTableFilters<SpaceInfo, [string]>(
  spaces,
  [{
    key: 'type',
    value: typeFilter,
    predicate: (s, v) => !v || v === 'all' || s.space_type === v,
    isActive: () => !!typeFilter.value && typeFilter.value !== 'all',
  }],
)

const columns: ColumnDef[] = [
  { key: 'name', label: t('pages.spacesPage.colSpace'), sortable: true },
  { key: 'space_type', label: lt('colType'), sortable: true },
  { key: 'visibility', label: lt('colVisibility'), sortable: true },
  { key: 'theme', label: t('pages.spacesPage.colTheme'), sortable: true },
  { key: 'category_count', label: t('pages.spacesPage.colCategories'), sortable: true },
  { key: '_actions', label: '', sortable: false },
]

const table = useDataTable<SpaceInfo>({
  rows: filteredSpaces,
  columns,
  keyFn: s => s.slug,
  searchFields: ['name', 'slug'],
  defaultSort: { column: 'name', direction: 'asc' },
  pageSize: 25,
})

const typeLabel = (s: SpaceInfo) => {
  const known = ['blog', 'wiki', 'notes'] as const
  const type = known.find(k => k === s.space_type)
  return type ? lt(`types.${type}`) : s.space_type
}
const visibilityLabel = (s: SpaceInfo) => lt(`visibility.${s.visibility}`)
const themeLabel = (s: SpaceInfo) => s.theme || t('pages.spacesPage.form.siteDefault', { value: defaultTheme.value })

const spacePath = (s: SpaceInfo, view = '') => `/s/${s.slug}${view}`
const menuItems = computed(() => [
  { id: 'open', label: lt('menu.open'), icon: 'i-carbon-launch' },
  { id: 'settings', label: lt('menu.settings'), icon: 'i-carbon-settings' },
  { id: 'customize', label: lt('menu.customize'), icon: 'i-carbon-color-palette' },
])
function handleMenuSelect(s: SpaceInfo, id: string) {
  const views: Record<string, string> = { open: '', settings: '/settings', customize: '/customize' }
  const view = views[id]
  if (view !== undefined) void router.push(spacePath(s, view))
}
function openSpace(s: SpaceInfo) {
  void router.push(spacePath(s))
}
</script>

<template>
  <PageHeader class="flex-wrap" :title="t('pages.spacesPage.title')" :count="t('pages.spacesPage.count', { n: spaces.length })">
    <template #actions>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showNewSpace = !showNewSpace"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewSpace ? t('pages.spacesPage.cancel') : t('pages.spacesPage.newSpace') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-4 sm:p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.spacesPage.loading')" />

    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- New space form -->
      <form v-if="showNewSpace" class="mb-4 max-w-xl p-3 bg-admin-surface rounded-md" @submit.prevent="_handleCreateSpace">
        <div class="flex flex-col sm:flex-row sm:items-end gap-3">
          <div class="flex-1 min-w-0">
            <FormField v-slot="{ id }" :label="t('pages.spacesPage.form.labelName')">
              <input
                :id="id"
                ref="nameInput"
                v-model="newSpaceName"
                :disabled="creatingSpace"
                type="text"
                :placeholder="t('pages.spacesPage.form.namePlaceholder')"
                class="input-base"
              >
            </FormField>
          </div>
          <div class="w-full sm:w-36">
            <FormField :label="t('pages.spacesPage.form.labelTheme')">
              <SearchSelect :aria-label="t('pages.spacesPage.form.labelTheme')" :disabled="creatingSpace" v-model="newSpaceTheme" :options="themeOptions" :placeholder="t('pages.spacesPage.form.siteDefault', { value: defaultTheme })" />
            </FormField>
          </div>
          <button
            class="btn-primary"
            :disabled="!newSpaceName.trim() || creatingSpace"
            type="submit"
          >
            {{ t('pages.spacesPage.form.create') }}
          </button>
        </div>
      </form>

      <DataTable
        :rows="table.rows.value"
        :columns="table.visibleColumns.value"
        :sort="table.sort.value"
        :page="table.page.value"
        :total-pages="table.totalPages.value"
        :has-next="table.hasNext.value"
        :has-prev="table.hasPrev.value"
        :total-count="table.filtered.value.length"
        :key-fn="s => s.slug"
        @sort="table.toggleSort"
        @next-page="table.nextPage"
        @prev-page="table.prevPage"
      >
        <template #toolbar>
          <DataTableToolbar
            v-model:search="table.search.value"
            :active-filter-count="activeFilterCount"
            :expanded-placeholder="lt('searchPlaceholder')"
          >
            <template #filters>
              <OptionSelect
                v-model="typeFilter"
                :options="typeOptions"
                :placeholder="lt('typeFilter')"
                :aria-label="lt('typeFilter')"
                icon="i-carbon-category"
                :clearable="false"
              />
            </template>
          </DataTableToolbar>
        </template>

        <template #row="{ row }">
          <td class="px-4 py-2.5 max-w-0 w-full" :title="row.name">
            <div class="flex items-center gap-2.5 min-w-0">
              <span class="space-glyph" aria-hidden="true">{{ row.name.charAt(0).toUpperCase() }}</span>
              <div class="min-w-0">
                <router-link :to="spacePath(row)" class="block font-medium text-admin-fg no-underline hover:text-admin-accent truncate">{{ row.name }}</router-link>
                <div class="text-[11px] text-admin-muted font-mono truncate">{{ row.slug }}</div>
              </div>
            </div>
          </td>
          <td class="px-4 py-2.5 text-xs cursor-pointer" @click="openSpace(row)">{{ typeLabel(row) }}</td>
          <td class="px-4 py-2.5 text-xs cursor-pointer" @click="openSpace(row)">
            <span v-if="row.visibility === 'public'">{{ visibilityLabel(row) }}</span>
            <Badge v-else variant="gray">{{ visibilityLabel(row) }}</Badge>
          </td>
          <td class="px-4 py-2.5 text-xs">
            <RouterLink :to="spacePath(row, '/customize')" class="text-admin-accent underline underline-offset-2">{{ themeLabel(row) }}</RouterLink>
          </td>
          <td class="px-4 py-2.5 text-xs text-admin-muted cursor-pointer" @click="openSpace(row)">{{ row.category_count }}</td>
          <td class="px-4 py-2.5 text-right">
            <RowMenu :label="t('common.actions')" :items="menuItems" @select="id => handleMenuSelect(row, id)" />
          </td>
        </template>

        <template #card="{ row }">
          <div class="flex items-center justify-between gap-2 mb-2">
            <button type="button" class="flex items-center gap-2.5 min-w-0 text-left border-none bg-transparent p-0 cursor-pointer" @click="openSpace(row)">
              <span class="space-glyph" aria-hidden="true">{{ row.name.charAt(0).toUpperCase() }}</span>
              <span class="min-w-0">
                <span class="block font-medium text-sm text-admin-fg truncate" :title="row.name">{{ row.name }}</span>
                <span class="block text-[11px] text-admin-muted font-mono truncate">{{ row.slug }}</span>
              </span>
            </button>
            <RowMenu :label="t('common.actions')" :items="menuItems" @select="id => handleMenuSelect(row, id)" />
          </div>
          <div class="data-card-field">
            <span class="data-card-label">{{ lt('colType') }}</span>
            <span class="data-card-value">{{ typeLabel(row) }}</span>
          </div>
          <div class="data-card-field">
            <span class="data-card-label">{{ lt('colVisibility') }}</span>
            <span class="data-card-value">{{ visibilityLabel(row) }}</span>
          </div>
          <div class="data-card-field">
            <span class="data-card-label">{{ t('pages.spacesPage.colTheme') }}</span>
            <span class="data-card-value">
              <RouterLink :to="spacePath(row, '/customize')" class="text-admin-accent underline underline-offset-2">{{ themeLabel(row) }}</RouterLink>
            </span>
          </div>
          <div class="data-card-field">
            <span class="data-card-label">{{ t('pages.spacesPage.colCategories') }}</span>
            <span class="data-card-value">{{ row.category_count }}</span>
          </div>
        </template>

        <template #empty>
          <EmptyState icon="i-carbon-categories">{{ t('pages.spacesPage.empty') }}</EmptyState>
        </template>
      </DataTable>
    </template>
  </div>
</template>

<style scoped>
.space-glyph {
  display: inline-flex; flex: none; align-items: center; justify-content: center;
  width: 28px; height: 28px; border-radius: 6px; font-size: 13px; font-weight: 600;
  background: var(--admin-accent-soft); color: var(--admin-accent-text);
}
</style>
