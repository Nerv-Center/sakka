<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import FilterPill from '@/components/ui/FilterPill.vue'

withDefaults(defineProps<{
  spaceOptions: { name: string; slug: string }[]
  categoryOptions: { name: string; slug: string }[]
  statusOptions: { name: string; slug: string }[]
  /** Space scope hides + locks the Space filter (and the cross-space Type filter). */
  showSpace?: boolean
  showType?: boolean
  compact?: boolean
}>(), {
  compact: undefined,
  showSpace: true,
  showType: true,
})

defineEmits<{
  'open-tag-filter': []
}>()

const search = defineModel<string>('search', { required: true })
const filterSpace = defineModel<string>('filterSpace', { required: true })
const filterCategory = defineModel<string[]>('filterCategory', { required: true })
const filterStatus = defineModel<string>('filterStatus', { required: true })
const filterType = defineModel<string>('filterType', { required: true })
const includeTags = defineModel<string[]>('includeTags', { required: true })
const excludeTags = defineModel<string[]>('excludeTags', { required: true })

const { t } = useI18n()

const tagFilterCount = computed(() => includeTags.value.length + excludeTags.value.length)

const hasActiveFilters = computed(() =>
  search.value || filterSpace.value || filterCategory.value.length > 0 || filterStatus.value || filterType.value
  || includeTags.value.length > 0 || excludeTags.value.length > 0
)

function clearFilter(key: 'search' | 'space' | 'category' | 'status' | 'type') {
  if (key === 'search') search.value = ''
  else if (key === 'space') { filterSpace.value = ''; filterCategory.value = [] }
  else if (key === 'category') filterCategory.value = []
  else if (key === 'status') filterStatus.value = ''
  else if (key === 'type') filterType.value = ''
}

function removeIncludeTag(tag: string) {
  includeTags.value = includeTags.value.filter(x => x !== tag)
}

function removeExcludeTag(tag: string) {
  excludeTags.value = excludeTags.value.filter(x => x !== tag)
}

function clearAllFilters() {
  search.value = ''
  filterSpace.value = ''
  filterCategory.value = []
  filterStatus.value = ''
  filterType.value = ''
  includeTags.value = []
  excludeTags.value = []
}
</script>

<template>
  <FilterBar
    v-model:search="search"
    :compact="compact"
    expandable="never"
    search-class="w-60 max-w-full"
    :placeholder="t('content.filterBar.searchPlaceholder')"
    :expanded-placeholder="t('content.filterBar.searchPlaceholder')"
    class="mb-6"
  >
    <template v-if="$slots.actions" #actions><slot name="actions" /></template>
    <template #filters>
      <!-- Location -->
      <SearchSelect v-if="showSpace" v-model="filterSpace" :options="spaceOptions" :placeholder="t('content.filterBar.space')" icon="i-carbon-folder" />
      <SearchSelect v-model="filterCategory" :options="categoryOptions" :placeholder="t('content.filterBar.category')" :disabled="showSpace && !filterSpace" multiple multi-display="dropdown" icon="i-carbon-category" />

      <!-- Metadata -->
      <button
        class="select-trigger h-7.5 px-2 text-xs gap-1"
        :class="tagFilterCount > 0 ? 'select-trigger-active text-admin-accent' : ''"
        @click="$emit('open-tag-filter')"
      >
        <div class="i-carbon-tag text-xs" :class="tagFilterCount > 0 ? 'text-admin-accent' : 'text-admin-muted'" />
        {{ t('content.filterBar.tags') }}
        <span v-if="tagFilterCount > 0" class="text-xs font-medium">({{ tagFilterCount }})</span>
      </button>
      <SearchSelect v-model="filterStatus" :options="statusOptions" :placeholder="t('content.filterBar.status')" icon="i-carbon-circle-dash" />
      <SearchSelect
        v-if="showType"
        v-model="filterType"
        :options="[
          { label: t('content.filterBar.typeBlog'), value: 'blog', color: 'bg-admin-surface text-admin-fg' },
          { label: t('content.filterBar.typeWiki'), value: 'wiki', color: 'bg-blue-50 text-blue-700' }, /* theme-token-allow: content-type palette */
          { label: t('content.filterBar.typeNotes'), value: 'notes', color: 'bg-amber-50 text-amber-700' },
        ]"
        :placeholder="t('content.filterBar.type')"
        label-key="label"
        value-key="value"
        icon="i-carbon-document"
      />
    </template>

    <template v-if="hasActiveFilters" #pills>
      <div class="flex items-center gap-1.5 mt-3 flex-wrap">
        <FilterPill v-if="search" @remove="clearFilter('search')">{{ t('content.filterBar.pillSearch', { value: search }) }}</FilterPill>
        <FilterPill v-if="showSpace && filterSpace" color="indigo" @remove="clearFilter('space')">{{ t('content.filterBar.pillSpace', { value: filterSpace }) }}</FilterPill>
        <FilterPill
          v-for="cat in filterCategory"
          :key="'cat-' + cat"
          color="indigo"
          @remove="filterCategory = filterCategory.filter(c => c !== cat)"
        >{{ cat }}</FilterPill>
        <FilterPill
          v-for="tag in includeTags"
          :key="'inc-' + tag"
          color="teal"
          @remove="removeIncludeTag(tag)"
        >+{{ tag }}</FilterPill>
        <FilterPill
          v-for="tag in excludeTags"
          :key="'exc-' + tag"
          color="red"
          @remove="removeExcludeTag(tag)"
        >-{{ tag }}</FilterPill>
        <FilterPill
          v-if="filterStatus"
          :color="filterStatus === 'draft' ? 'amber' : filterStatus === 'scheduled' ? 'indigo' : 'emerald'"
          @remove="clearFilter('status')"
        >{{ statusOptions.find(option => option.slug === filterStatus)?.name ?? filterStatus }}</FilterPill>
        <FilterPill v-if="showType && filterType" @remove="clearFilter('type')">{{ filterType }}</FilterPill>
        <button
          class="text-xs text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer"
          @click="clearAllFilters"
        >
          {{ t('content.filterBar.clearAll') }}
        </button>
      </div>
    </template>
  </FilterBar>
</template>
