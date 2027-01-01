<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, computed, provide, useSlots, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorPanes } from '@/composables/useEditorPanes'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import EditorViewSwitch from './EditorViewSwitch.vue'
import PublishState from './PublishState.vue'

export interface UiEditorGroup {
  key: string
  label: string
  icon: string
}

const props = defineProps<{
  groups: UiEditorGroup[]
  activeGroup: string
  readOnly?: boolean
  isDirty: boolean
  saving: boolean
  saveDisabled?: boolean
  saveStatus: 'idle' | 'saved' | 'error'
  building?: boolean
  /** The controls are being reloaded; they take no input until it ends. */
  busy?: boolean
  hideConfig?: boolean
  hideFilter?: boolean
  /** Keep controls above a preview whose width is part of the task. */
  configPlacement?: 'side' | 'top'
  /** Saving goes live: show Publish and Published / Unpublished changes. */
  publishes?: boolean
  /** The failed publish wrote part of the change before it stopped. */
  partlyLive?: boolean
  hideRefresh?: boolean
}>()

const emit = defineEmits<{
  'update:activeGroup': [key: string]
  save: []
  reset: []
  'refresh-preview': []
}>()

const { t } = useI18n()
const { t: publishText } = usePageEditorI18n()

const slots = useSlots()
const { editorRoot, compact, activePane, showControls, showPreview } = useEditorPanes()
watch(compact, small => {
  if (small && !props.activeGroup) emit('update:activeGroup', props.groups[0]?.key ?? '')
})

const filterText = ref('')

// Clear filter when switching groups
function toggleGroup(key: string) {
  filterText.value = ''
  if (!compact.value && props.activeGroup === key) {
    emit('update:activeGroup', '')
  } else {
    emit('update:activeGroup', key)
  }
}

const panelOpen = computed(() => props.activeGroup !== '' && !props.hideConfig)
const hasBottomPanel = computed(() => !!slots['bottom-panel'])
const bottomPanelCollapsed = ref(false)
const singleGroup = computed(() => props.groups.length === 1)

const activeLabel = computed(() => {
  const group = props.groups.find(g => g.key === props.activeGroup)
  return group?.label ?? ''
})

// --- Resizable side panel ---
const PANEL_MIN = 200
const PANEL_MAX = 400
const PANEL_DEFAULT = 280
const panelWidth = ref(PANEL_DEFAULT)
const isResizing = ref(false)

function onResizeStart(e: MouseEvent) {
  e.preventDefault()
  isResizing.value = true
  const startX = e.clientX
  const startWidth = panelWidth.value

  function onMove(e: MouseEvent) {
    const delta = e.clientX - startX
    panelWidth.value = Math.min(PANEL_MAX, Math.max(PANEL_MIN, startWidth + delta))
  }

  function onUp() {
    isResizing.value = false
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onUp)
  }

  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)
}

// --- Preview area width tracking (ResizeObserver) ---
const previewAreaRef = ref<HTMLElement | null>(null)
const previewWidth = ref(0)
let resizeObserver: ResizeObserver | null = null

// Provide previewWidth so child components (e.g. CssUnitInput) can inject it
provide('uiEditorPreviewWidth', previewWidth)

// A failed publish can be run again even though nothing is edited.
const canSave = computed(() => props.isDirty || (!!props.publishes && props.saveStatus === 'error'))

async function handleKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key === 's') {
    e.preventDefault()
    // Commit native change-on-blur fields before reading dirty/validity state.
    const focused = document.activeElement
    if (focused instanceof HTMLInputElement || focused instanceof HTMLTextAreaElement) focused.blur()
    await nextTick()
    if (!props.saveDisabled && !props.saving && canSave.value && !props.readOnly) emit('save')
  }
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown)
  if (previewAreaRef.value) {
    resizeObserver = new ResizeObserver((entries) => {
      for (const entry of entries) {
        previewWidth.value = Math.round(entry.contentRect.width)
      }
    })
    resizeObserver.observe(previewAreaRef.value)
  }
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown)
  resizeObserver?.disconnect()
})

defineExpose({ filterText, previewWidth, showPreviewPane: () => { activePane.value = 'preview' } })
</script>

<template>
  <div ref="editorRoot" class="ui-editor" :class="{ 'ui-editor-compact': compact, 'ui-editor-top': configPlacement === 'top' }">
    <!-- Toolbar -->
    <div class="ui-toolbar">
      <slot name="toolbar-start" />

      <div class="flex-1"></div>

      <!-- Save status -->
      <PublishState v-if="publishes" :dirty="isDirty && !readOnly" :failed="saveStatus === 'error'" :partly-live="partlyLive" />
      <template v-else>
        <span class="text-xs text-admin-muted" v-if="saveStatus === 'saved' && !isDirty">
          <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>{{ t('ui.uiEditor.saved') }}
        </span>
        <span class="text-xs text-admin-warning-text" v-else-if="!readOnly && isDirty">
          {{ t('ui.uiEditor.unsavedChanges') }}
        </span>
      </template>

      <!-- Building indicator -->
      <span v-if="building && !publishes" class="text-xs text-admin-accent flex items-center gap-1">
        <div class="i-carbon-renew text-sm animate-spin"></div>
        {{ t('ui.uiEditor.building') }}
      </span>

      <!-- Refresh preview -->
      <button
        v-if="!hideRefresh"
        class="text-xs px-2.5 py-1 rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft cursor-pointer transition-colors flex items-center gap-1"
        @click="emit('refresh-preview')"
      >
        <div class="i-carbon-renew text-sm"></div>
        {{ t('ui.uiEditor.refresh') }}
      </button>

      <!-- Reset -->
      <button
        v-if="!readOnly && isDirty"
        class="text-xs px-2.5 py-1 rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft cursor-pointer transition-colors"
        @click="emit('reset')"
      >
        {{ t('ui.uiEditor.reset') }}
      </button>

      <!-- Save -->
      <button
        v-if="!readOnly"
        class="btn-primary flex items-center gap-1.5"
        :disabled="!canSave || saving || saveDisabled"
        @click="emit('save')"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ publishes ? (saving ? publishText('publishing') : publishText('publish')) : (saving ? t('ui.uiEditor.saving') : t('ui.uiEditor.save')) }}
      </button>
    </div>

    <EditorViewSwitch v-if="compact && !hideConfig" v-model="activePane" />

    <!-- Body: activity bar + panel + preview -->
    <div class="ui-body">
      <!-- Activity bar (icon strip) — only when multiple groups -->
      <div v-if="!singleGroup" v-show="showControls" class="activity-bar">
        <button
          v-for="group in groups"
          :key="group.key"
          class="ab-icon"
          :class="activeGroup === group.key && 'ab-icon-active'"
          :title="group.label"
          :aria-pressed="activeGroup === group.key"
          @click="toggleGroup(group.key)"
        >
          <div :class="group.icon" class="text-base"></div>
          <span class="ab-label">{{ group.label }}</span>
        </button>
      </div>

      <!-- Side panel (config) with slide transition -->
      <Transition name="panel-slide">
        <div
          v-if="panelOpen"
          v-show="showControls"
          data-testid="editor-controls"
          class="side-panel"
          :class="{ 'side-panel-resizing': isResizing }"
          :style="compact || configPlacement === 'top' ? { width: '100%', minWidth: 0 } : { width: panelWidth + 'px', minWidth: panelWidth + 'px' }"
          data-settings-detail
        >
          <div v-if="configPlacement !== 'top'" class="panel-header">
            <span class="panel-title">{{ activeLabel }}</span>
            <input
              v-if="!hideFilter"
              v-model="filterText"
              data-search
              class="panel-filter"
              :placeholder="t('ui.uiEditor.filterPlaceholder')"
              @keydown.escape="filterText = ''"
            >
            <button v-if="!compact" class="panel-close" @click="emit('update:activeGroup', ''); filterText = ''" :title="t('ui.uiEditor.closePanel')">
              <div class="i-carbon-close text-sm"></div>
            </button>
          </div>
          <div class="panel-body" :inert="busy || undefined" :aria-busy="busy || undefined">
            <slot name="config" />
          </div>
          <!-- Resize handle -->
          <div v-if="!compact && configPlacement !== 'top'" class="panel-resize-handle" @mousedown="onResizeStart"></div>
        </div>
      </Transition>

      <!-- Single-group reopen tab — visible when panel is closed and no activity bar -->
      <button
        v-if="singleGroup && !panelOpen"
        class="panel-reopen"
        :title="t('ui.uiEditor.showPanel', { label: groups[0]?.label ?? t('ui.uiEditor.panel') })"
        @click="emit('update:activeGroup', groups[0]?.key ?? '')"
      >
        <div :class="groups[0]?.icon" class="text-sm"></div>
      </button>

      <!-- Preview column: preview + optional bottom panel -->
      <div v-show="hideConfig || showPreview" class="preview-column" ref="previewAreaRef" data-testid="editor-preview">
        <div class="preview-area">
          <slot name="preview" />
        </div>
        <div v-if="hasBottomPanel" class="bottom-panel" :class="{ 'bottom-panel-collapsed': bottomPanelCollapsed }">
          <button class="bottom-panel-toggle" @click="bottomPanelCollapsed = !bottomPanelCollapsed" :title="bottomPanelCollapsed ? t('ui.uiEditor.expandPanel') : t('ui.uiEditor.collapsePanel')">
            <div class="text-xs" :class="bottomPanelCollapsed ? 'i-carbon-chevron-up' : 'i-carbon-chevron-down'"></div>
          </button>
          <div v-show="!bottomPanelCollapsed" class="bottom-panel-body">
            <slot name="bottom-panel" />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ui-editor {
  flex: 1;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  height: 100%;
  min-height: 0;
  min-width: 0;
}

/* ── Toolbar ── */
.ui-toolbar {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.5rem 1rem;
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
  min-height: 44px;
  flex-wrap: wrap;
}

/* ── Body ── */
.ui-body {
  flex: 1;
  display: flex;
  overflow: hidden;
  min-height: 0;
}

/* ── Activity bar ── */
.activity-bar {
  width: 48px;
  background: var(--admin-accent-soft);
  border-right: 1px solid var(--admin-border);
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 0.4rem 0;
  gap: 0.15rem;
  flex-shrink: 0;
}

.ab-icon {
  width: 38px;
  height: 38px;
  border: none;
  background: none;
  color: var(--admin-muted);
  cursor: pointer;
  border-radius: 6px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.1rem;
  transition: all 0.15s;
  position: relative;
}
.ab-icon:hover { color: var(--admin-fg); background: var(--admin-accent-soft); }
.ab-icon-active { color: var(--admin-accent); }
.ab-icon-active::before {
  content: '';
  position: absolute;
  left: 0;
  top: 7px;
  bottom: 7px;
  width: 2px;
  background: var(--admin-accent);
  border-radius: 0 2px 2px 0;
}
.ab-label {
  font-size: 0.5rem;
  line-height: 1;
  letter-spacing: 0.02em;
}

/* ── Side panel ── */
.side-panel {
  background: var(--admin-surface);
  border-right: 1px solid var(--admin-border);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  position: relative;
  flex-shrink: 0;
}
.side-panel-resizing {
  user-select: none;
}

/* Slide transition */
.panel-slide-enter-active,
.panel-slide-leave-active {
  transition: width 0.15s ease, min-width 0.15s ease, opacity 0.15s ease;
  overflow: hidden;
}
.panel-slide-enter-from,
.panel-slide-leave-to {
  width: 0px !important;
  min-width: 0px !important;
  opacity: 0;
}

.panel-header {
  display: flex;
  align-items: center;
  padding: 0.55rem 0.85rem;
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}
.panel-title {
  font-size: 0.7rem;
  font-weight: 700;
  color: var(--admin-fg);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  flex: 1;
}
.panel-filter {
  flex: 1;
  padding: 0.25rem 0.5rem;
  font-size: 0.65rem;
  border: 1px solid transparent;
  border-radius: 4px;
  outline: none;
  background: transparent;
  color: var(--admin-muted);
  min-width: 0;
}
.panel-filter:focus {
  border-color: var(--admin-border);
  background: var(--admin-bg);
}
.panel-filter::placeholder {
  color: var(--admin-muted);
}

.panel-close {
  width: 22px;
  height: 22px;
  border: none;
  background: none;
  color: var(--admin-muted);
  cursor: pointer;
  border-radius: 4px;
  display: flex;
  align-items: center;
  justify-content: center;
}
.panel-close:hover { background: var(--admin-accent-soft); color: var(--admin-fg); }

.panel-body {
  flex: 1;
  overflow-y: auto;
  padding: 0.75rem 0.85rem;
}

/* ── Single-group reopen tab ── */
.panel-reopen {
  width: 24px;
  background: var(--admin-accent-soft);
  border: none;
  border-right: 1px solid var(--admin-border);
  color: var(--admin-muted);
  cursor: pointer;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding-top: 0.6rem;
  flex-shrink: 0;
  transition: color 0.15s, background 0.15s;
}
.panel-reopen:hover {
  color: var(--admin-accent-text);
  background: var(--admin-accent-soft);
}

/* ── Preview column (preview + bottom panel) ── */
.preview-column {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
}

.preview-area {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
}

/* ── Bottom panel ── */
.bottom-panel {
  flex-shrink: 0;
  border-top: 1px solid var(--admin-border);
  background: var(--admin-surface);
}

.bottom-panel-toggle {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 18px;
  border: none;
  background: none;
  color: var(--admin-muted);
  cursor: pointer;
  transition: color 0.15s, background 0.15s;
}
.bottom-panel-toggle:hover {
  color: var(--admin-accent-text);
  background: var(--admin-accent-soft);
}

.bottom-panel-collapsed .bottom-panel-toggle {
  border-bottom: none;
}

/* ── Panel resize handle ── */
.panel-resize-handle {
  position: absolute;
  top: 0;
  right: -3px;
  width: 6px;
  height: 100%;
  cursor: col-resize;
  z-index: 10;
}
.panel-resize-handle:hover,
.side-panel-resizing .panel-resize-handle {
  background: var(--admin-accent-soft);
}
.ui-editor-top .ui-body, .ui-editor-compact .ui-body { flex-direction: column; }
.ui-editor-top .activity-bar, .ui-editor-compact .activity-bar { width: auto; flex-direction: row; padding: .25rem .75rem; gap: .5rem; border-right: 0; border-bottom: 1px solid var(--admin-border); overflow-x: auto; }
.ui-editor-top .ab-icon, .ui-editor-compact .ab-icon { width: auto; min-width: 5rem; min-height: 2.75rem; flex-direction: row; gap: .375rem; padding-inline: .5rem; }
.ui-editor-top .ab-label, .ui-editor-compact .ab-label { font-size: .75rem; white-space: nowrap; }
.ui-editor-top .ab-icon-active::before, .ui-editor-compact .ab-icon-active::before { left: .5rem; right: .5rem; top: auto; bottom: 0; width: auto; height: 2px; }
.ui-editor-compact .side-panel { flex: 1; min-height: 0; border-right: 0; }
.ui-editor-compact .preview-column { min-height: 0; }
.ui-editor-compact .ui-toolbar { padding: .5rem .75rem; gap: .5rem; }
.ui-toolbar :deep(button) { flex-shrink: 0; }
.panel-body { min-width: 0; }
.ui-editor-top:not(.ui-editor-compact) .side-panel { max-height: 45%; border-right: 0; border-bottom: 1px solid var(--admin-border); }
.ui-editor-top .preview-column { min-height: 0; }
@media (prefers-reduced-motion: reduce) {
  .panel-slide-enter-active, .panel-slide-leave-active { transition: none; }
}
</style>
