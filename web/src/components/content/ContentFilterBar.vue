<script setup lang="ts">
import { computed } from 'vue'
import SearchSelect from '@/components/SearchSelect.vue'

defineProps<{
  spaceOptions: { name: string; slug: string }[]
  categoryOptions: { name: string; slug: string }[]
  statusOptions: { name: string; slug: string }[]
}>()

defineEmits<{
  'open-tag-filter': []
}>()

const search = defineModel<string>('search', { required: true })
const filterSpace = defineModel<string>('filterSpace', { required: true })
const filterCategory = defineModel<string>('filterCategory', { required: true })
const filterStatus = defineModel<string>('filterStatus', { required: true })
const filterType = defineModel<string>('filterType', { required: true })
const includeTags = defineModel<string[]>('includeTags', { required: true })
const excludeTags = defineModel<string[]>('excludeTags', { required: true })

const tagFilterCount = computed(() => includeTags.value.length + excludeTags.value.length)

const hasActiveFilters = computed(() =>
  search.value || filterSpace.value || filterCategory.value || filterStatus.value || filterType.value
  || includeTags.value.length > 0 || excludeTags.value.length > 0
)

function clearFilter(key: 'search' | 'space' | 'category' | 'status' | 'type') {
  if (key === 'search') search.value = ''
  else if (key === 'space') { filterSpace.value = ''; filterCategory.value = '' }
  else if (key === 'category') filterCategory.value = ''
  else if (key === 'status') filterStatus.value = ''
  else if (key === 'type') filterType.value = ''
}

function removeIncludeTag(tag: string) {
  includeTags.value = includeTags.value.filter(t => t !== tag)
}

function removeExcludeTag(tag: string) {
  excludeTags.value = excludeTags.value.filter(t => t !== tag)
}

const typeOptions = [
  { label: 'Blog', value: 'blog', color: 'bg-gray-50 text-gray-700' },
  { label: 'Wiki', value: 'wiki', color: 'bg-blue-50 text-blue-700' },
  { label: 'Notes', value: 'notes', color: 'bg-amber-50 text-amber-700' },
]

function clearAllFilters() {
  search.value = ''
  filterSpace.value = ''
  filterCategory.value = ''
  filterStatus.value = ''
  filterType.value = ''
  includeTags.value = []
  excludeTags.value = []
}
</script>

<template>
  <!-- Filter controls -->
  <div class="flex items-center gap-3 mb-3">
    <div class="relative flex-1 max-w-xs">
      <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-gray-400 text-sm pointer-events-none"></div>
      <input
        v-model="search"
        type="text"
        placeholder="Search title, tags, slug..."
        class="input-base w-full pl-8"
      >
    </div>
    <SearchSelect v-model="filterSpace" :options="spaceOptions" placeholder="All spaces" />
    <SearchSelect v-model="filterCategory" :options="categoryOptions" placeholder="All categories" :disabled="!filterSpace" />
    <button
      class="input-base w-auto flex items-center gap-1.5 cursor-pointer"
      @click="$emit('open-tag-filter')"
    >
      Tags{{ tagFilterCount > 0 ? ` (${tagFilterCount})` : '' }}
      <div class="i-carbon-filter text-xs text-gray-400"></div>
    </button>
    <SearchSelect v-model="filterStatus" :options="statusOptions" placeholder="All status" />
    <select
      v-model="filterType"
      class="input-base w-auto cursor-pointer"
    >
      <option value="">All types</option>
      <option v-for="t in typeOptions" :key="t.value" :value="t.value">{{ t.label }}</option>
    </select>
  </div>

  <!-- Active filter pills -->
  <div v-if="hasActiveFilters" class="flex items-center gap-2 mb-4 flex-wrap">
    <span
      v-if="search"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-gray-100 text-gray-700"
    >
      search: {{ search }}
      <button class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="clearFilter('search')">&times;</button>
    </span>
    <span
      v-if="filterSpace"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
    >
      space: {{ filterSpace }}
      <button class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="clearFilter('space')">&times;</button>
    </span>
    <span
      v-if="filterCategory"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
    >
      category: {{ filterCategory }}
      <button class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="clearFilter('category')">&times;</button>
    </span>
    <span
      v-for="tag in includeTags"
      :key="'inc-' + tag"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-teal-50 text-teal-700"
    >
      +{{ tag }}
      <button class="text-teal-400 hover:text-teal-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="removeIncludeTag(tag)">&times;</button>
    </span>
    <span
      v-for="tag in excludeTags"
      :key="'exc-' + tag"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-red-50 text-red-700"
    >
      -{{ tag }}
      <button class="text-red-400 hover:text-red-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="removeExcludeTag(tag)">&times;</button>
    </span>
    <span
      v-if="filterStatus"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs"
      :class="filterStatus === 'draft' ? 'bg-amber-50 text-amber-700' : 'bg-emerald-50 text-emerald-700'"
    >
      {{ filterStatus }}
      <button
        class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
        :class="filterStatus === 'draft' ? 'text-amber-400 hover:text-amber-700' : 'text-emerald-400 hover:text-emerald-700'"
        @click="clearFilter('status')"
      >&times;</button>
    </span>
    <span
      v-if="filterType"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs"
      :class="typeOptions.find(t => t.value === filterType)?.color ?? 'bg-gray-50 text-gray-700'"
    >
      {{ filterType }}
      <button class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none opacity-60 hover:opacity-100" @click="clearFilter('type')">&times;</button>
    </span>
    <button
      class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer underline"
      @click="clearAllFilters"
    >
      Clear all
    </button>
  </div>
</template>
