<script setup lang="ts">
import { useSlots } from 'vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import BulkActionBar from '@/components/ui/BulkActionBar.vue'

defineProps<{
  /** Bound via v-model:search to the FilterBar's search input. */
  search: string
  /** Number of currently active filters (drives the "active" dot on mobile). */
  activeFilterCount?: number
  /** Number of selected rows — drives BulkActionBar visibility. */
  selectedCount?: number
  /** Placeholder for the search input. */
  placeholder?: string
  /** Expanded placeholder for the search input. */
  expandedPlaceholder?: string
  /** FilterBar size variant. */
  size?: 'sm' | 'md' | 'lg'
  /** `data-testid` of the search input. */
  searchTestId?: string
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'clearSelection': []
}>()

const slots = useSlots()

function onSearchUpdate(value: string) {
  emit('update:search', value)
}

function onClearSelection() {
  emit('clearSelection')
}
</script>

<template>
  <FilterBar
    :search="search"
    :size="size ?? 'md'"
    :placeholder="placeholder"
    :expanded-placeholder="expandedPlaceholder"
    :search-test-id="searchTestId"
    @update:search="onSearchUpdate"
  >
    <template v-if="slots.filters" #filters>
      <slot name="filters" />
    </template>
    <template v-if="slots.actions" #actions>
      <slot name="actions" />
    </template>
    <template v-if="slots.pills" #pills>
      <slot name="pills" />
    </template>
  </FilterBar>

  <BulkActionBar
    v-if="selectedCount && selectedCount > 0"
    :count="selectedCount"
    @clear="onClearSelection"
  >
    <slot name="bulkActions" />
  </BulkActionBar>
</template>
