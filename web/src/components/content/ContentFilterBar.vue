<script setup lang="ts">
import { ref, computed } from 'vue'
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
const filterCategory = defineModel<string[]>('filterCategory', { required: true })
const filterStatus = defineModel<string>('filterStatus', { required: true })
const filterType = defineModel<string>('filterType', { required: true })
const includeTags = defineModel<string[]>('includeTags', { required: true })
const excludeTags = defineModel<string[]>('excludeTags', { required: true })

const tagFilterCount = computed(() => includeTags.value.length + excludeTags.value.length)

const hasActiveFilters = computed(() =>
  search.value || filterSpace.value || filterCategory.value.length > 0 || filterStatus.value || filterType.value
  || includeTags.value.length > 0 || excludeTags.value.length > 0
)

// Expandable search
const searchFocused = ref(false)
const searchLocked = ref(false)
const searchExpanded = computed(() => searchFocused.value || searchLocked.value || !!search.value)

function onSearchFocus() { searchFocused.value = true }
function onSearchBlur() { searchFocused.value = false }
function toggleLock() { searchLocked.value = !searchLocked.value }

function clearFilter(key: 'search' | 'space' | 'category' | 'status' | 'type') {
  if (key === 'search') search.value = ''
  else if (key === 'space') { filterSpace.value = ''; filterCategory.value = [] }
  else if (key === 'category') filterCategory.value = []
  else if (key === 'status') filterStatus.value = ''
  else if (key === 'type') filterType.value = ''
}

function removeIncludeTag(tag: string) {
  includeTags.value = includeTags.value.filter(t => t !== tag)
}

function removeExcludeTag(tag: string) {
  excludeTags.value = excludeTags.value.filter(t => t !== tag)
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
  <!-- Filter bar: search | divider | filter buttons -->
  <div class="flex items-center gap-2 mb-3">
    <!-- Expandable search -->
    <div class="relative flex items-center">
      <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-sm pointer-events-none" :class="searchFocused ? 'text-indigo-500' : 'text-gray-400'" />
      <input
        v-model="search"
        type="text"
        class="input-base pl-8 transition-all duration-250"
        :class="searchExpanded ? 'w-64' : 'w-40'"
        :placeholder="searchExpanded ? 'Search title, tags, slug...' : 'Search...'"
        @focus="onSearchFocus"
        @blur="onSearchBlur"
      />
      <!-- Lock icon: appears on focus or when locked -->
      <button
        v-show="searchFocused || searchLocked"
        class="absolute right-1.5 top-1/2 -translate-y-1/2 w-5 h-5 flex items-center justify-center rounded cursor-pointer border-none transition-all"
        :class="searchLocked ? 'text-indigo-500 bg-indigo-50' : 'text-gray-300 bg-transparent hover:text-gray-500 hover:bg-gray-100'"
        :title="searchLocked ? 'Unlock search' : 'Lock search open'"
        @mousedown.prevent="toggleLock"
      >
        <div :class="searchLocked ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="text-xs" />
      </button>
    </div>

    <!-- Divider -->
    <div class="w-px h-6 bg-gray-200 mx-0.5" />

    <!-- Filter buttons — all uniform style -->
    <SearchSelect v-model="filterSpace" :options="spaceOptions" placeholder="Space" />
    <SearchSelect v-model="filterCategory" :options="categoryOptions" placeholder="Category" :disabled="!filterSpace" multiple />
    <button
      class="input-base w-auto flex items-center gap-1.5 cursor-pointer text-sm"
      :class="tagFilterCount > 0 ? 'border-indigo-300 bg-indigo-50 text-indigo-700' : ''"
      @click="$emit('open-tag-filter')"
    >
      <div class="i-carbon-tag text-xs" :class="tagFilterCount > 0 ? 'text-indigo-500' : 'text-gray-400'" />
      Tags
      <span v-if="tagFilterCount > 0" class="text-xs font-medium">({{ tagFilterCount }})</span>
      <div class="i-carbon-chevron-down text-[10px]" :class="tagFilterCount > 0 ? 'text-indigo-400' : 'text-gray-400'" />
    </button>
    <SearchSelect v-model="filterStatus" :options="statusOptions" placeholder="Status" />
    <SearchSelect
      v-model="filterType"
      :options="[
        { label: 'Blog', value: 'blog', color: 'bg-gray-50 text-gray-700' },
        { label: 'Wiki', value: 'wiki', color: 'bg-blue-50 text-blue-700' },
        { label: 'Notes', value: 'notes', color: 'bg-amber-50 text-amber-700' },
      ]"
      placeholder="Type"
      label-key="label"
      value-key="value"
    />
  </div>

  <!-- Active filter pills -->
  <div v-if="hasActiveFilters" class="flex items-center gap-1.5 mb-4 flex-wrap">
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
      v-for="cat in filterCategory"
      :key="'cat-' + cat"
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
    >
      {{ cat }}
      <button class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="filterCategory = filterCategory.filter(c => c !== cat)">&times;</button>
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
      class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-gray-100 text-gray-700"
    >
      {{ filterType }}
      <button class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none text-gray-400 hover:text-gray-700" @click="clearFilter('type')">&times;</button>
    </span>
    <button
      class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer"
      @click="clearAllFilters"
    >
      Clear all
    </button>
  </div>
</template>
