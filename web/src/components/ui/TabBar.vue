<script setup lang="ts">
import { ref, watch } from 'vue'
import { useTabs } from 'mood-web/vue'

/**
 * A strip of tabs on mood-web's tabs behaviour: arrow keys, Home and End, the roving tab order and `aria-selected`
 * are written by it. `modelValue` is the id of the selected tab. `domId`, `testId` and `controls` let a page keep
 * the ids its panel and its tests refer to; the page owns the panel.
 */
export interface TabBarTab { id: string; label: string; count?: number; domId?: string; testId?: string; controls?: string }

const props = defineProps<{ modelValue: string; tabs: TabBarTab[]; label: string }>()
const emit = defineEmits<{ 'update:modelValue': [id: string] }>()

const tablist = ref<HTMLElement | null>(null)
const { controller } = useTabs(tablist, () => ({
  selected: props.modelValue,
  activation: 'automatic' as const,
  onSelectedChange: (id: string | null) => { if (id !== null && id !== props.modelValue) emit('update:modelValue', id) },
}))

watch(() => props.modelValue, id => { if (controller.value && controller.value.selected !== id) controller.value.setSelected(id) })
</script>

<template>
  <div ref="tablist" class="tab-group flex-wrap" role="tablist" :aria-label="label">
    <button v-for="tab in tabs" :id="tab.domId" :key="tab.id" type="button" role="tab" class="tab-btn"
      :class="modelValue === tab.id && 'tab-btn-active'" :data-value="tab.id" :data-testid="tab.testId" :aria-controls="tab.controls">
      {{ tab.label }}<span v-if="tab.count !== undefined" class="font-normal text-admin-muted">{{ ` ${tab.count}` }}</span>
    </button>
  </div>
</template>

<style scoped>
.tab-btn:focus-visible { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: -2px; }
</style>
