<script setup lang="ts">
import { ref, watch } from 'vue'
import { RouterLink, type RouteLocationRaw } from 'vue-router'
import { useTabs } from 'mood-web/vue'

/**
 * A strip of tabs on mood-web's tabs behaviour: arrow keys, Home and End, the roving tab order and `aria-selected`
 * are written by it. `modelValue` is the id of the selected tab and the parent owns it: a choice only emits
 * `update:modelValue`, and the selection changes when the parent passes the new id back.
 * `domId`, `testId` and `controls` let a page keep the ids its panel and its tests refer to; the page owns the panel.
 * `size: 'sm'` draws smaller tabs, for narrow side panels.
 * A tab with `to` is a router link: a click or Enter follows the link itself (and so does a middle click), and
 * `update:modelValue` is emitted only for a choice made with the arrow keys, Home or End.
 */
export interface TabBarTab { id: string; label: string; count?: number | string; domId?: string; testId?: string; controls?: string; to?: RouteLocationRaw }

const props = defineProps<{ modelValue: string; tabs: TabBarTab[]; label: string; size?: 'sm' }>()
const emit = defineEmits<{ 'update:modelValue': [id: string] }>()

const tablist = ref<HTMLElement | null>(null)
const { controller } = useTabs(tablist, () => ({
  selected: props.modelValue,
  activation: 'automatic' as const,
  // Returning false leaves the selection to the parent. A click on a link tab is already handled by the router link
  // (it prevents the default, which mood-web then skips), so only keys and plain buttons reach this.
  beforeSelect: (id: string) => { emit('update:modelValue', id); return false },
}))

watch(() => props.modelValue, id => { if (controller.value && controller.value.selected !== id) controller.value.setSelected(id) })
</script>

<template>
  <div ref="tablist" class="tab-group flex-wrap" role="tablist" :aria-label="label">
    <component :is="tab.to === undefined ? 'button' : RouterLink" v-for="tab in tabs" :id="tab.domId" :key="tab.id"
      v-bind="tab.to === undefined ? { type: 'button' } : { to: tab.to }" role="tab" class="tab-btn no-underline"
      :class="[modelValue === tab.id && 'tab-btn-active', size === 'sm' && 'tab-btn-sm']" :data-value="tab.id" :data-testid="tab.testId" :aria-controls="tab.controls">
      {{ tab.label }}<span v-if="tab.count !== undefined" class="font-normal text-admin-muted">{{ ` ${tab.count}` }}</span>
    </component>
  </div>
</template>

<style scoped>
.tab-btn:focus-visible { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: -2px; }
</style>
