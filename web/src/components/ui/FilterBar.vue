<script setup lang="ts">
import { ref, computed, useSlots } from 'vue'
import { useI18n } from 'vue-i18n'
import FilterSheet from '@/components/ui/FilterSheet.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'

const { t } = useI18n()

const props = withDefaults(defineProps<{
  size?: 'sm' | 'md' | 'lg'
  /** Collapse filters according to a containing panel instead of the viewport. */
  compact?: boolean
  expandable?: 'auto' | 'always' | 'never'
  placeholder?: string
  expandedPlaceholder?: string
  /** Override the search wrapper's default width classes (e.g. "flex-1 max-w-xs") */
  searchClass?: string
  /** `data-testid` of the search input, for pages whose tests address it. */
  searchTestId?: string
}>(), {
  compact: undefined,
  size: 'md',
  expandable: 'auto',
})

const slots = useSlots()
const mobileViewport = useBreakpoint('(max-width: 767px)')
const isMobile = computed(() => props.compact ?? mobileViewport.value)

const search = defineModel<string>('search', { required: true })

const isExpandable = computed(() =>
  props.expandable === 'always' ? true : props.expandable === 'never' ? false : props.size !== 'sm'
)

const resolvedExpandedPlaceholder = computed(() =>
  props.expandedPlaceholder || props.placeholder || t('ui.filterBar.searchPlaceholder')
)

// Search expand/lock state
const searchFocused = ref(false)
const searchLocked = ref(false)
const searchExpanded = computed(() =>
  isExpandable.value && (searchFocused.value || searchLocked.value || !!search.value)
)

function onSearchFocus() { searchFocused.value = true }
function onSearchBlur() { searchFocused.value = false }
function toggleLock() { searchLocked.value = !searchLocked.value }

const currentPlaceholder = computed(() =>
  searchExpanded.value ? resolvedExpandedPlaceholder.value : (props.placeholder ?? t('ui.filterBar.searchPlaceholder'))
)

// Size configuration
const sz = computed(() => {
  switch (props.size) {
    case 'sm': return {
      bar: 'gap-1.5',
      searchWidth: 'w-44',
      searchExpandedWidth: 'w-44',
      searchIcon: 'left-2 top-1/2 -translate-y-1/2 text-xs',
      searchInput: 'py-1 pl-7 pr-2.5 text-xs',
      searchInputExpanded: 'py-1 pl-7 pr-2.5 text-xs',
      divider: 'w-px h-4.5 bg-admin-border mx-0.5',
      lock: 'w-4 h-4 right-1',
      lockIcon: 'text-[10px]',
      actionsGap: 'gap-1',
    }
    case 'lg': return {
      bar: 'gap-2.5',
      searchWidth: 'w-55',
      searchExpandedWidth: 'w-80',
      searchIcon: 'left-3 top-1/2 -translate-y-1/2 text-base',
      searchInput: 'py-2 pl-9 pr-3.5 text-sm',
      searchInputExpanded: 'py-2 pl-9 pr-8 text-sm',
      divider: 'w-px h-7 bg-admin-border mx-1',
      lock: 'w-6 h-6 right-1.5',
      lockIcon: 'text-sm',
      actionsGap: 'gap-2',
    }
    default: return {
      bar: 'gap-2',
      searchWidth: 'w-40',
      searchExpandedWidth: 'w-64',
      searchIcon: 'left-2.5 top-1/2 -translate-y-1/2 text-sm',
      searchInput: 'py-1.5 pl-8 pr-3 text-sm',
      searchInputExpanded: 'py-1.5 pl-8 pr-7 text-sm',
      divider: 'w-px h-6 bg-admin-border mx-0.5',
      lock: 'w-5 h-5 right-1.5',
      lockIcon: 'text-xs',
      actionsGap: 'gap-1.5',
    }
  }
})

const searchWrapClasses = computed(() => {
  if (props.searchClass) return props.searchClass
  return searchExpanded.value ? sz.value.searchExpandedWidth : sz.value.searchWidth
})
</script>

<template>
  <div>
  <!-- Bar row -->
  <div class="flex flex-wrap items-center" :class="sz.bar">
    <slot name="prepend" />

    <!-- Search. On narrow widths it fills the row; when actions share the bar
         it takes a row of its own, so the filter button and the actions wrap
         below it instead of squeezing it. -->
    <div
      class="relative flex items-center transition-all duration-250"
      :class="isMobile ? (slots.actions ? 'basis-full' : 'flex-1') : searchWrapClasses"
    >
      <div
        class="i-carbon-search absolute pointer-events-none"
        :class="[sz.searchIcon, searchFocused ? 'text-admin-accent' : 'text-admin-muted']"
      />
      <input
        v-model="search"
        data-search
        type="text"
        :data-testid="searchTestId"
        class="w-full rounded-md border-none ring-1 ring-admin-control-border bg-admin-surface text-admin-fg outline-none focus:ring-admin-accent transition-all duration-250"
        :class="searchExpanded ? sz.searchInputExpanded : sz.searchInput"
        :placeholder="currentPlaceholder"
        :aria-label="placeholder || t('ui.filterBar.searchPlaceholder')"
        @focus="onSearchFocus"
        @blur="onSearchBlur"
      />
      <button
        v-if="isExpandable && !isMobile"
        v-show="searchFocused || searchLocked"
        class="absolute top-1/2 -translate-y-1/2 flex items-center justify-center rounded cursor-pointer border-none transition-all"
        :class="[
          sz.lock,
          searchLocked
            ? 'text-admin-accent-text bg-admin-accent-soft'
            : 'text-admin-muted bg-transparent hover:text-admin-fg hover:bg-admin-accent-soft'
        ]"
        :title="searchLocked ? t('ui.filterBar.unlockSearch') : t('ui.filterBar.lockSearch')"
        @mousedown.prevent="toggleLock"
      >
        <div :class="[searchLocked ? 'i-carbon-locked' : 'i-carbon-unlocked', sz.lockIcon]" />
      </button>
    </div>

    <!-- Desktop: inline filters -->
    <template v-if="!isMobile && slots.filters">
      <div :class="sz.divider" />
      <slot name="filters" />
    </template>

    <!-- Mobile: filter sheet -->
    <FilterSheet v-if="isMobile && slots.filters">
      <slot name="filters" />
    </FilterSheet>

    <!-- Actions (pushed right) -->
    <div v-if="slots.actions" class="ml-auto flex items-center" :class="sz.actionsGap">
      <slot name="actions" />
    </div>
  </div>

  <!-- Pills row -->
  <div v-if="slots.pills">
    <slot name="pills" />
  </div>
  </div>
</template>
