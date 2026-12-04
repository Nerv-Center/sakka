<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watchPostEffect } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ResolvedGroupDef } from './useShellNav'
import { EDITOR_SPLIT_MIN_WIDTH } from '@/composables/useEditorPanes'

const { t } = useI18n()

const props = withDefaults(defineProps<{
  groups: ResolvedGroupDef[]
  activeId: string
  label: string
  /** Width-testing canvases must never lose a column to navigation. */
  alwaysHorizontal?: boolean
  /** Leave out the navigation and render only the page (the phone menu replaces it). */
  hideNav?: boolean
}>(), { alwaysHorizontal: false, hideNav: false })
const emit = defineEmits<{ navigate: [path: string] }>()

const root = ref<HTMLElement | null>(null)
const nav = ref<HTMLElement | null>(null)
const availableWidth = ref(0)
// Yield the sidebar before it forces split editors into compact mode. Otherwise
// removing it later gives them enough space to expand as the window gets smaller.
const sidebarWidth = 208
const horizontal = computed(() => props.alwaysHorizontal
  || availableWidth.value <= sidebarWidth + EDITOR_SPLIT_MIN_WIDTH)
let observer: ResizeObserver | undefined
onMounted(() => {
  if (!root.value) return
  availableWidth.value = root.value.getBoundingClientRect().width
  if (typeof ResizeObserver === 'undefined') return
  observer = new ResizeObserver(entries => {
    const width = entries[0]?.contentRect.width
    if (width && width > 0) availableWidth.value = width
  })
  observer.observe(root.value)
})
onBeforeUnmount(() => observer?.disconnect())

watchPostEffect(() => {
  // Re-evaluate after route, permissions, or available space changes.
  void props.activeId
  void props.groups
  void horizontal.value
  void availableWidth.value
  const container = nav.value
  if (!container) return
  // A resize may finish after a keyboard user has focused another destination.
  // Keep that focused control visible instead of jumping back to the route.
  const focused = container.contains(document.activeElement)
    ? document.activeElement?.closest<HTMLElement>('.kanri-subnav-item') : null
  const target = focused ?? container.querySelector<HTMLElement>('[aria-current="page"]')
  if (!target) return
  const bounds = container.getBoundingClientRect()
  const item = target.getBoundingClientRect()
  // Scroll only this navigation region, never the page or its editor draft.
  if (item.left < bounds.left) container.scrollLeft += item.left - bounds.left
  else if (item.right > bounds.right) container.scrollLeft += item.right - bounds.right
  if (item.top < bounds.top) container.scrollTop += item.top - bounds.top
  else if (item.bottom > bounds.bottom) container.scrollTop += item.bottom - bounds.bottom
})
</script>

<template>
  <div ref="root" class="workspace-navigation" :style="{ '--workspace-sidebar-width': `${sidebarWidth}px` }">
    <div class="workspace-layout" :class="{ 'workspace-layout--horizontal': horizontal }">
      <nav v-if="groups.length && !hideNav" ref="nav" class="kanri-subnav" :aria-label="label">
        <div v-for="group in groups" :key="group.id" class="navigation-group" role="group" :aria-label="t(group.titleKey)">
          <div v-if="groups.length > 1" class="kanri-subnav-sec" aria-hidden="true">{{ t(group.titleKey) }}</div>
          <button v-for="view in group.views" :key="view.id" type="button"
            class="kanri-subnav-item" :class="{ on: activeId === view.id }"
            :data-testid="`kanri-view-${view.id}`"
            :aria-current="activeId === view.id ? 'page' : undefined"
            @click="emit('navigate', view.path)">
            <span :class="view.icon" aria-hidden="true"></span>{{ t(view.labelKey) }}
          </button>
        </div>
      </nav>
      <slot />
    </div>
  </div>
</template>

<style scoped>
.workspace-navigation { flex: 1; min-width: 0; min-height: 0; display: flex; }
.workspace-layout { flex: 1; min-width: 0; min-height: 0; display: flex; }
.kanri-subnav { width: var(--workspace-sidebar-width); flex: 0 0 var(--workspace-sidebar-width); padding: 12px 10px; overflow: auto; background: var(--admin-surface); border-right: 1px solid var(--admin-border); scrollbar-width: thin; scrollbar-color: var(--admin-border) var(--admin-surface); overscroll-behavior: contain; }
.navigation-group { display: flex; flex-direction: column; gap: 2px; }
.navigation-group + .navigation-group { margin-top: 14px; }
.kanri-subnav-sec { margin: 4px 8px 6px; font-size: 10px; text-transform: uppercase; letter-spacing: .08em; color: var(--admin-muted); }
.kanri-subnav-item { display: flex; align-items: center; gap: 9px; width: 100%; min-height: 36px; padding: 7px 9px; border: 0; border-radius: 7px; background: transparent; color: var(--admin-fg); font: inherit; font-size: 13px; cursor: pointer; text-align: left; }
.kanri-subnav-item > span { flex-shrink: 0; }
.kanri-subnav-item:hover { background: var(--admin-accent-soft); }
.kanri-subnav-item.on { background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 600; }
.kanri-subnav-item:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: -2px; }
.workspace-layout--horizontal { flex-direction: column; }
.workspace-layout--horizontal .kanri-subnav { display: flex; align-items: center; width: auto; flex: 0 0 auto; padding: 6px 8px; overflow-x: auto; overflow-y: hidden; border-right: 0; border-bottom: 1px solid var(--admin-border); }
.workspace-layout--horizontal .navigation-group { flex: 0 0 auto; flex-direction: row; align-items: center; gap: 4px; }
.workspace-layout--horizontal .navigation-group + .navigation-group { margin: 0 0 0 8px; padding-left: 8px; border-left: 1px solid var(--admin-border); }
.workspace-layout--horizontal .kanri-subnav-sec { display: none; }
.workspace-layout--horizontal .kanri-subnav-item { flex: 0 0 auto; width: auto; white-space: nowrap; }
</style>
