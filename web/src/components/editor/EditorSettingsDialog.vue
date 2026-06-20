<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted, provide, readonly } from 'vue'
import { useI18n } from 'vue-i18n'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import AppearanceSettings from './AppearanceSettings.vue'
import { getUserPreferences, updateUserPreferences } from '@/api/client'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { useAdminTheme } from '@/composables/useAdminTheme'

const emit = defineEmits<{ close: []; change: []; 'clear-cache': [] }>()

const { t } = useI18n()

// Outline rail position (key kept as SIDEBAR_SIDE for prefs continuity with prior versions)
const outlineSide = ref<'left' | 'right'>('right')
// Outline rail placement: inline (docked in editor column) or floating (overlays content).
const outlinePlacement = ref<'inline' | 'floating' | 'pinned'>('inline')
const splitLocked = ref(false)
const splitRatio = ref(50)
const previewLayout = ref<'split' | 'tab'>('split')
const wordWrap = ref(false)
const fontSize = ref(13)
const lineNumbersOn = ref(true)
const tabSize = ref(4)
const showWhitespace = ref(false)
const tabMovesFocus = ref(false)
const vimModeOn = ref(false)
const spellCheckOn = ref(false)
const autosaveInterval = ref(2000)

// Key mapping: localStorage key → preference key (same names for simplicity)
const PREF_KEYS = {
  [STORAGE_KEYS.SIDEBAR_SIDE]: 'sidebar-side',
  [STORAGE_KEYS.SIDEBAR_MODE]: 'sidebar-mode',
  [STORAGE_KEYS.EDITOR_SPLIT_LOCKED]: 'split-locked',
  [STORAGE_KEYS.EDITOR_SPLIT]: 'split-ratio',
  [STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT]: 'preview-layout',
  [STORAGE_KEYS.EDITOR_WORDWRAP]: 'word-wrap',
  [STORAGE_KEYS.EDITOR_FONTSIZE]: 'font-size',
  [STORAGE_KEYS.EDITOR_LINE_NUMBERS]: 'line-numbers',
  [STORAGE_KEYS.EDITOR_TAB_SIZE]: 'tab-size',
  [STORAGE_KEYS.EDITOR_SHOW_WHITESPACE]: 'show-whitespace',
  [STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS]: 'tab-moves-focus',
  [STORAGE_KEYS.EDITOR_VIM_MODE]: 'vim-mode',
  [STORAGE_KEYS.EDITOR_SPELL_CHECK]: 'spell-check',
  [STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL]: 'autosave-interval',
} as const

function loadFromMap(prefs: Record<string, string>) {
  outlineSide.value = (prefs['sidebar-side'] as any) || 'right'
  outlinePlacement.value = (prefs['sidebar-mode'] === 'floating' || prefs['sidebar-mode'] === 'pinned' ? prefs['sidebar-mode'] : 'inline') as 'inline' | 'floating' | 'pinned'
  splitLocked.value = prefs['split-locked'] === '1'
  splitRatio.value = parseFloat(prefs['split-ratio'] ?? '50')
  previewLayout.value = (prefs['preview-layout'] as any) || 'split'
  wordWrap.value = prefs['word-wrap'] === '1'
  fontSize.value = parseInt(prefs['font-size'] ?? '13', 10)
  lineNumbersOn.value = prefs['line-numbers'] !== '0' // default on
  tabSize.value = parseInt(prefs['tab-size'] ?? '4', 10)
  showWhitespace.value = prefs['show-whitespace'] === '1'
  tabMovesFocus.value = prefs['tab-moves-focus'] === '1'
  vimModeOn.value = prefs['vim-mode'] === '1'
  spellCheckOn.value = prefs['spell-check'] === '1'
  autosaveInterval.value = parseInt(prefs['autosave-interval'] ?? '2000', 10)
}

onMounted(async () => {
  // Load from localStorage first (fast)
  const local: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) local[prefKey] = val
  }
  loadFromMap(local)

  // Then try to load from API (authoritative, overrides local)
  try {
    const { preferences } = await getUserPreferences()
    if (Object.keys(preferences).length > 0) {
      loadFromMap(preferences)
      // Sync API values back to localStorage
      for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
        if (preferences[prefKey]) localStorage.setItem(lsKey, preferences[prefKey])
      }
      emit('change')
    }
  } catch {
    // API unavailable — localStorage values are fine
  }
})

let saveTimer: ReturnType<typeof setTimeout> | null = null

function set(key: string, value: string) {
  // Write to localStorage immediately (fast local cache)
  localStorage.setItem(key, value)
  emit('change')

  // Debounce API save (batch rapid changes like slider drags)
  if (saveTimer) clearTimeout(saveTimer)
  saveTimer = setTimeout(saveToApi, 500)
}

function saveToApi() {
  const prefs: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) prefs[prefKey] = val
  }
  updateUserPreferences(prefs).catch((e) => { console.warn('Failed to save preferences:', e) })
}

function setOutlineSide(side: 'left' | 'right') { outlineSide.value = side; set(STORAGE_KEYS.SIDEBAR_SIDE, side) }
function setOutlinePlacement(p: 'inline' | 'floating' | 'pinned') { outlinePlacement.value = p; set(STORAGE_KEYS.SIDEBAR_MODE, p) }
function setSplitLocked(locked: boolean) { splitLocked.value = locked; set(STORAGE_KEYS.EDITOR_SPLIT_LOCKED, locked ? '1' : '0') }
function setSplitRatio(ratio: number) { splitRatio.value = Math.max(15, Math.min(85, ratio)); set(STORAGE_KEYS.EDITOR_SPLIT, String(splitRatio.value)) }
function resetSplit() { setSplitRatio(50); setSplitLocked(false) }
function setPreviewLayout(layout: 'split' | 'tab') { previewLayout.value = layout; set(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, layout) }
function setWordWrap(wrap: boolean) { wordWrap.value = wrap; set(STORAGE_KEYS.EDITOR_WORDWRAP, wrap ? '1' : '0') }
function setFontSize(size: number) { fontSize.value = Math.max(10, Math.min(24, size)); set(STORAGE_KEYS.EDITOR_FONTSIZE, String(fontSize.value)) }
function setLineNumbersOn(on: boolean) { lineNumbersOn.value = on; set(STORAGE_KEYS.EDITOR_LINE_NUMBERS, on ? '1' : '0') }
function setTabSize(n: number) { tabSize.value = n; set(STORAGE_KEYS.EDITOR_TAB_SIZE, String(n)) }
function setShowWhitespace(on: boolean) { showWhitespace.value = on; set(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE, on ? '1' : '0') }
function setTabMovesFocus(on: boolean) { tabMovesFocus.value = on; set(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS, on ? '1' : '0') }
function setVimMode(on: boolean) { vimModeOn.value = on; set(STORAGE_KEYS.EDITOR_VIM_MODE, on ? '1' : '0') }
function setSpellCheck(on: boolean) { spellCheckOn.value = on; set(STORAGE_KEYS.EDITOR_SPELL_CHECK, on ? '1' : '0') }
function setAutosaveInterval(ms: number) { autosaveInterval.value = ms; set(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL, String(ms)) }

// Tab state
type SettingsTab = 'layout' | 'editor' | 'appearance' | 'accessibility'
const activeTab = ref<SettingsTab>('layout')

const categories = computed<{ key: SettingsTab; label: string; icon: string }[]>(() => [
  { key: 'layout',        label: t('editor.editorSettingsDialog.catLayout'),        icon: 'i-carbon-template' },
  { key: 'editor',        label: t('editor.editorSettingsDialog.catEditor'),        icon: 'i-carbon-text-font' },
  { key: 'appearance',    label: t('editor.editorSettingsDialog.catAppearance'),    icon: 'i-carbon-color-palette' },
  { key: 'accessibility', label: t('editor.editorSettingsDialog.catAccessibility'), icon: 'i-carbon-accessibility' },
])

// Search across ALL settings. Each entry's id matches a
// data-setting-id attribute on the corresponding row in the right
// pane so we can jump-to-and-highlight on result selection.
interface SettingsEntry {
  id: string
  category: SettingsTab
  label: string
  description: string
  /** Extra search terms — option labels, alternative names, etc. */
  keywords?: string
}
const settingsIndex = computed<SettingsEntry[]>(() => [
  // Layout
  { id: 'outline-position',  category: 'layout', label: t('editor.editorSettingsDialog.si.outlinePosition.label'), description: t('editor.editorSettingsDialog.si.outlinePosition.desc'), keywords: 'left right side' },
  { id: 'outline-placement', category: 'layout', label: t('editor.editorSettingsDialog.si.outlinePlacement.label'), description: t('editor.editorSettingsDialog.si.outlinePlacement.desc'), keywords: 'inline floating pinned overlay docked' },
  { id: 'preview-layout',    category: 'layout', label: t('editor.editorSettingsDialog.si.previewLayout.label'), description: t('editor.editorSettingsDialog.si.previewLayout.desc'), keywords: 'split tab' },
  { id: 'split-lock',        category: 'layout', label: t('editor.editorSettingsDialog.si.splitLock.label'), description: t('editor.editorSettingsDialog.si.splitLock.desc') },
  { id: 'split-ratio',       category: 'layout', label: t('editor.editorSettingsDialog.si.splitRatio.label'), description: t('editor.editorSettingsDialog.si.splitRatio.desc') },

  // Editor
  { id: 'word-wrap',         category: 'editor', label: t('editor.editorSettingsDialog.si.wordWrap.label'), description: t('editor.editorSettingsDialog.si.wordWrap.desc') },
  { id: 'line-numbers',      category: 'editor', label: t('editor.editorSettingsDialog.si.lineNumbers.label'), description: t('editor.editorSettingsDialog.si.lineNumbers.desc'), keywords: 'gutter' },
  { id: 'tab-size',          category: 'editor', label: t('editor.editorSettingsDialog.si.tabSize.label'), description: t('editor.editorSettingsDialog.si.tabSize.desc'), keywords: 'indent 2 4 8' },
  { id: 'show-whitespace',   category: 'editor', label: t('editor.editorSettingsDialog.si.showWhitespace.label'), description: t('editor.editorSettingsDialog.si.showWhitespace.desc'), keywords: 'invisible characters dots' },
  { id: 'vim-mode',          category: 'editor', label: t('editor.editorSettingsDialog.si.vimMode.label'), description: t('editor.editorSettingsDialog.si.vimMode.desc'), keywords: 'modal keymap' },
  { id: 'spell-check',       category: 'editor', label: t('editor.editorSettingsDialog.si.spellCheck.label'), description: t('editor.editorSettingsDialog.si.spellCheck.desc'), keywords: 'spelling typos' },
  { id: 'autosave-interval', category: 'editor', label: t('editor.editorSettingsDialog.si.autosaveInterval.label'), description: t('editor.editorSettingsDialog.si.autosaveInterval.desc'), keywords: 'save debounce timer' },
  { id: 'font-size',         category: 'editor', label: t('editor.editorSettingsDialog.si.fontSize.label'), description: t('editor.editorSettingsDialog.si.fontSize.desc') },

  // Appearance
  { id: 'theme-mode',        category: 'appearance', label: t('editor.editorSettingsDialog.si.themeMode.label'), description: t('editor.editorSettingsDialog.si.themeMode.desc'), keywords: 'dark light auto color scheme' },
  { id: 'seed',              category: 'appearance', label: t('editor.editorSettingsDialog.si.seed.label'), description: t('editor.editorSettingsDialog.si.seed.desc'), keywords: 'color picker accent palette' },
  { id: 'bg-preset',         category: 'appearance', label: t('editor.editorSettingsDialog.si.bgPreset.label'), description: t('editor.editorSettingsDialog.si.bgPreset.desc'), keywords: 'paper slate white sepia background' },
  { id: 'font-display',      category: 'appearance', label: t('editor.editorSettingsDialog.si.fontDisplay.label'), description: t('editor.editorSettingsDialog.si.fontDisplay.desc'), keywords: 'serif sans typography font' },
  { id: 'rail-style',        category: 'appearance', label: t('editor.editorSettingsDialog.si.railStyle.label'), description: t('editor.editorSettingsDialog.si.railStyle.desc'), keywords: 'sidebar rail' },
  { id: 'editor-theme',      category: 'appearance', label: t('editor.editorSettingsDialog.si.editorTheme.label'), description: t('editor.editorSettingsDialog.si.editorTheme.desc'), keywords: 'codemirror cm6' },

  // Accessibility
  { id: 'contrast',          category: 'accessibility', label: t('editor.editorSettingsDialog.si.contrast.label'), description: t('editor.editorSettingsDialog.si.contrast.desc'), keywords: 'wcag aaa accessibility contrast' },
  { id: 'focus-ring',        category: 'accessibility', label: t('editor.editorSettingsDialog.si.focusRing.label'), description: t('editor.editorSettingsDialog.si.focusRing.desc'), keywords: 'keyboard outline focus' },
  { id: 'reduce-motion',     category: 'accessibility', label: t('editor.editorSettingsDialog.si.reduceMotion.label'), description: t('editor.editorSettingsDialog.si.reduceMotion.desc'), keywords: 'animation transition motion' },
  { id: 'tab-moves-focus',   category: 'accessibility', label: t('editor.editorSettingsDialog.si.tabMovesFocus.label'), description: t('editor.editorSettingsDialog.si.tabMovesFocus.desc'), keywords: 'keyboard tab' },
])

const searchQuery = ref('')
const searchResults = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  if (!q) return []
  return settingsIndex.value.filter(s => {
    const haystack = `${s.label} ${s.description} ${s.keywords ?? ''} ${categories.value.find(c => c.key === s.category)?.label ?? ''}`.toLowerCase()
    return haystack.includes(q)
  }).slice(0, 12)
})

// Filtering is "active" when the user has typed something AND there's
// at least one match. A query with zero matches falls back to showing
// everything — per user feedback: "if it finds nothing then we just
// show everything".
const isFiltering = computed(() => searchQuery.value.trim() !== '' && searchResults.value.length > 0)
const matchingIds = computed<Set<string>>(() => new Set(searchResults.value.map(r => r.id)))
const matchingCategories = computed<Set<SettingsTab>>(() => new Set(searchResults.value.map(r => r.category)))

const visibleCategories = computed(() => {
  if (!isFiltering.value) return categories.value
  return categories.value.filter(c => matchingCategories.value.has(c.key))
})

// True when the given setting should be visible right now. Used in
// the right pane's settings rows: when filtering, only matched rows
// show; otherwise all rows show.
function isSettingVisible(id: string): boolean {
  return !isFiltering.value || matchingIds.value.has(id)
}

// Expose search context to nested settings components (e.g.
// AppearanceSettings) so they can apply the same v-show pattern to
// their own rows without prop-drilling.
provide('settingsSearchContext', {
  isFiltering: readonly(isFiltering),
  matchingIds: readonly(matchingIds),
  isSettingVisible,
})

// Auto-switch activeTab to a matching category when the current tab
// gets filtered out. Avoids staring at a blank pane while typing.
watch([isFiltering, matchingCategories], () => {
  if (isFiltering.value && !matchingCategories.value.has(activeTab.value)) {
    const first = visibleCategories.value[0]
    if (first) activeTab.value = first.key
  }
})

// Keyboard navigation in the search results dropdown.
const highlightedResultIdx = ref(0)
watch(searchResults, () => { highlightedResultIdx.value = 0 })

// Keep the highlighted result scrolled into view as the user arrows
// past the dropdown's max-height overflow. block:'nearest' keeps the
// scroll minimal — no jump when the item is already visible.
watch(highlightedResultIdx, async (idx) => {
  await nextTick()
  const el = document.getElementById(`settings-search-result-${idx}`)
  el?.scrollIntoView({ block: 'nearest' })
})

function onSearchKeydown(e: KeyboardEvent) {
  const results = searchResults.value
  if (!results.length) return
  switch (e.key) {
    case 'ArrowDown':
      e.preventDefault()
      highlightedResultIdx.value = Math.min(highlightedResultIdx.value + 1, results.length - 1)
      break
    case 'ArrowUp':
      e.preventDefault()
      highlightedResultIdx.value = Math.max(highlightedResultIdx.value - 1, 0)
      break
    case 'Enter':
      e.preventDefault()
      selectSearchResult(results[highlightedResultIdx.value]!)
      break
  }
}

function categoryLabelFor(cat: SettingsTab): string {
  return categories.value.find(c => c.key === cat)?.label ?? cat
}

// Template ref to the AppearanceSettings instance so we can pop its
// Advanced collapsible when search navigates to a setting nested
// inside it (rail-style, editor-theme).
const appearanceRef = ref<{ expandAdvanced: () => void } | null>(null)

/** Click a result: switch to that setting's category, then scroll the
 *  matching row into view and flash a brief highlight. */
async function selectSearchResult(entry: SettingsEntry) {
  activeTab.value = entry.category
  searchQuery.value = ''
  await nextTick()
  if (entry.category === 'appearance' && (entry.id === 'rail-style' || entry.id === 'editor-theme')) {
    appearanceRef.value?.expandAdvanced()
    await nextTick()
  }
  const el = document.querySelector(`[data-setting-id="${entry.id}"]`) as HTMLElement | null
  if (!el) return
  el.scrollIntoView({ block: 'center', behavior: 'smooth' })
  el.classList.add('setting-highlight')
  setTimeout(() => el.classList.remove('setting-highlight'), 1500)
}

// --- Accessibility: reduce motion / contrast / focus-ring come from
// useAdminTheme so the resolved attributes on <html> stay driven from
// one source of truth.
const {
  reduceMotion, setReduceMotion,
  contrast, setContrast,
  focusRing, setFocusRing,
} = useAdminTheme()
const reduceMotionOptions = computed(() => [
  { value: 'auto' as const, label: t('editor.editorSettingsDialog.reduceMotion.matchOs'),   desc: t('editor.editorSettingsDialog.reduceMotion.matchOsDesc') },
  { value: 'on'   as const, label: t('editor.editorSettingsDialog.reduceMotion.alwaysOn'),  desc: t('editor.editorSettingsDialog.reduceMotion.alwaysOnDesc') },
  { value: 'off'  as const, label: t('editor.editorSettingsDialog.reduceMotion.alwaysOff'), desc: t('editor.editorSettingsDialog.reduceMotion.alwaysOffDesc') },
])
const contrastOptions = computed(() => [
  { value: 'normal' as const, label: t('editor.editorSettingsDialog.contrast.normal'), desc: t('editor.editorSettingsDialog.contrast.normalDesc') },
  { value: 'high'   as const, label: t('editor.editorSettingsDialog.contrast.high'),   desc: t('editor.editorSettingsDialog.contrast.highDesc') },
])
const focusRingOptions = computed(() => [
  { value: 'default' as const, label: t('editor.editorSettingsDialog.focusRing.default'), desc: t('editor.editorSettingsDialog.focusRing.defaultDesc') },
  { value: 'strong'  as const, label: t('editor.editorSettingsDialog.focusRing.strong'),  desc: t('editor.editorSettingsDialog.focusRing.strongDesc') },
])
</script>

<template>
  <EditorDialog :title="t('editor.editorSettingsDialog.title')" size="xl" flush-body @close="emit('close')">
    <template #header>
      <div class="relative w-full max-w-md">
        <span class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-admin-muted text-xs" aria-hidden="true"></span>
        <input
          v-model="searchQuery"
          type="search"
          class="w-full pl-7 pr-7 py-1 text-xs rounded border border-admin-border bg-admin-surface text-admin-fg placeholder-admin-muted focus:outline-none focus:border-admin-accent"
          :placeholder="t('editor.editorSettingsDialog.searchPlaceholder')"
          :aria-label="t('editor.editorSettingsDialog.searchAriaLabel')"
          aria-autocomplete="list"
          :aria-activedescendant="searchResults.length ? `settings-search-result-${highlightedResultIdx}` : undefined"
          @keydown.escape="searchQuery = ''"
          @keydown="onSearchKeydown"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="absolute right-1.5 top-1/2 -translate-y-1/2 text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-0.5"
          :aria-label="t('editor.editorSettingsDialog.clearSearch')"
          @click="searchQuery = ''"
        ><span class="i-carbon-close text-xs"></span></button>
        <div
          v-if="searchQuery && searchResults.length"
          class="absolute left-0 right-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-md shadow-lg max-h-72 overflow-y-auto z-10"
        >
          <button
            v-for="(r, idx) in searchResults"
            :id="`settings-search-result-${idx}`"
            :key="r.id"
            role="option"
            :aria-selected="idx === highlightedResultIdx"
            class="w-full text-left px-3 py-2 text-xs cursor-pointer border-none border-b border-admin-border last:border-b-0 transition-colors"
            :class="idx === highlightedResultIdx ? 'bg-admin-accent-soft' : 'bg-admin-surface hover:bg-admin-accent-soft'"
            @mouseenter="highlightedResultIdx = idx"
            @click="selectSearchResult(r)"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="text-admin-fg font-medium truncate">{{ r.label }}</span>
              <span class="text-[10px] text-admin-accent shrink-0">{{ categoryLabelFor(r.category) }}</span>
            </div>
            <div class="text-[11px] text-admin-muted mt-0.5 truncate">{{ r.description }}</div>
          </button>
        </div>
        <div
          v-else-if="searchQuery && searchResults.length === 0"
          class="absolute left-0 right-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-md shadow-lg z-10 px-3 py-2 text-xs text-admin-muted italic"
        >{{ t('editor.editorSettingsDialog.noMatch', { query: searchQuery }) }}</div>
      </div>
    </template>
    <div class="flex-1 flex min-h-0">
      <!-- Left nav: category list. The search moved into the dialog
           title bar (v2) so the nav can stay clean and full-height.
           When a search filter is active, only categories that have
           matching settings show. -->
      <nav class="w-12 sm:w-44 shrink-0 border-r border-admin-border bg-admin-bg py-3 overflow-y-auto">
        <button
          v-for="cat in visibleCategories"
          :key="cat.key"
          class="flex items-center justify-center sm:justify-start gap-2 w-full text-left px-2 sm:px-4 py-2 text-xs cursor-pointer border-none bg-transparent transition-colors border-l-2"
          :class="activeTab === cat.key
            ? 'border-l-admin-accent bg-admin-accent-soft text-admin-accent font-medium'
            : 'border-l-transparent text-admin-muted hover:bg-admin-accent-soft hover:text-admin-fg'"
          :title="cat.label"
          @click="activeTab = cat.key"
        >
          <span :class="cat.icon" class="text-[15px] sm:text-[13px] shrink-0"></span>
          <span class="hidden sm:inline">{{ cat.label }}</span>
        </button>
      </nav>

      <!-- Right content: scrollable. Each category's content lives inside
           its own v-if block; the old live-layout preview is now scoped
           to the Layout category instead of always being visible. -->
      <div class="flex-1 min-w-0 overflow-y-auto px-5 py-4 space-y-5">
      <!-- Live layout preview — only relevant for Layout settings -->
      <div v-if="activeTab === 'layout'" class="rounded-lg border border-admin-border bg-admin-bg p-3">
        <!-- Window chrome row: pinned rails sit outside the editor frame -->
        <div class="flex gap-1" style="height: 110px">
          <!-- Pinned outline (left, window chrome) -->
          <div v-if="outlinePlacement === 'pinned' && outlineSide === 'left'" class="w-7 shrink-0 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent flex flex-col items-stretch pt-1 gap-0.5 px-1">
            <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
          </div>
        <div class="flex-1 flex flex-col rounded-md border border-admin-border bg-admin-surface overflow-hidden shadow-sm relative">
          <!-- Top bar -->
          <div class="h-3.5 bg-admin-bg border-b border-admin-border flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-1.5 h-1.5 rounded-full bg-admin-border"></div>
            <div class="w-8 h-1 rounded bg-admin-border"></div>
            <div class="flex-1"></div>
            <div class="w-1.5 h-1.5 rounded bg-admin-border"></div>
            <div class="w-1.5 h-1.5 rounded bg-admin-border"></div>
            <div class="w-6 h-1.5 rounded bg-admin-accent"></div>
          </div>
          <!-- Header -->
          <div class="h-4 border-b border-admin-border flex items-center px-1.5 shrink-0">
            <div class="w-16 h-1.5 rounded bg-admin-border"></div>
          </div>
          <!-- Format bar -->
          <div class="h-3 border-b border-admin-border flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-2 h-1 rounded bg-admin-border"></div>
            <div class="w-2 h-1 rounded bg-admin-border"></div>
            <div class="w-2 h-1 rounded bg-admin-border"></div>
          </div>
          <!-- Tab bar (tab mode only) -->
          <div v-if="previewLayout === 'tab'" class="h-3.5 border-b border-admin-border flex items-center px-1.5 gap-2 shrink-0">
            <div class="px-1 border-b border-admin-accent"><div class="w-4 h-1 rounded bg-admin-accent"></div></div>
            <div class="w-4 h-1 rounded bg-admin-border"></div>
          </div>
          <!-- Body -->
          <div class="flex-1 flex overflow-hidden relative">
            <!-- Outline rail on left, inline (docked in column flow) -->
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'left'" class="w-7 shrink-0 border-r border-admin-border bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
            <!-- Editor pane -->
            <div
              class="bg-[#1e1e2e] flex flex-col p-1 gap-0.5"
              :style="previewLayout === 'split' ? { flex: splitRatio + ' 1 0%' } : { flex: 1 }"
            >
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: wordWrap ? '100%' : '70%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '90%' : '110%' }"></div>
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: '50%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '80%' : '95%' }"></div>
            </div>
            <!-- Split handle + preview (split mode only) -->
            <template v-if="previewLayout === 'split'">
              <div class="w-0.5 bg-admin-accent shrink-0"></div>
              <div class="bg-admin-surface flex flex-col p-1 gap-0.5" :style="{ flex: (100 - splitRatio) + ' 1 0%' }">
                <div class="w-8 h-1 rounded bg-admin-fg"></div>
                <div class="w-10 h-0.5 rounded bg-admin-border"></div>
                <div class="w-6 h-3 rounded bg-admin-bg"></div>
              </div>
            </template>
            <!-- Outline rail on right, inline (docked in column flow) -->
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'right'" class="w-7 shrink-0 border-l border-admin-border bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
            <!-- Floating outline overlay (absolute, doesn't push the editor pane) -->
            <div
              v-if="outlinePlacement === 'floating'"
              class="absolute top-0 bottom-0 w-7 bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1 shadow-md ring-1 ring-admin-accent"
              :class="outlineSide === 'left' ? 'left-0' : 'right-0'"
            >
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
          </div>
          <!-- Status bar -->
          <div class="h-2.5 bg-[#1e1e2e] border-t border-[#313244] flex items-center px-1.5 shrink-0">
            <div class="w-1 h-1 rounded-full bg-emerald-400"></div>
          </div>
        </div>
          <!-- Pinned outline (right, window chrome) -->
          <div v-if="outlinePlacement === 'pinned' && outlineSide === 'right'" class="w-7 shrink-0 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent flex flex-col items-stretch pt-1 gap-0.5 px-1">
            <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
          </div>
        </div>
      </div>

      <!-- Layout tab -->
      <div v-if="activeTab === 'layout'" class="space-y-6">
        <!-- Outline rail -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionOutlineRail') }}</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="outline-position" v-show="isSettingVisible('outline-position')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.outlinePosition') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.outlinePosition.desc') }}</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none cursor-pointer transition-colors" :class="outlineSide === 'left' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlineSide('left')">{{ t('editor.editorSettingsDialog.left') }}</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="outlineSide === 'right' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlineSide('right')">{{ t('editor.editorSettingsDialog.right') }}</button>
              </div>
            </div>

            <div class="flex items-center justify-between gap-3" data-setting-id="outline-placement" v-show="isSettingVisible('outline-placement')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.outlinePlacement') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.outlinePlacementDesc') }}</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none cursor-pointer transition-colors" :class="outlinePlacement === 'inline' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlinePlacement('inline')">{{ t('editor.editorSettingsDialog.inline') }}</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="outlinePlacement === 'floating' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlinePlacement('floating')">{{ t('editor.editorSettingsDialog.floating') }}</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="outlinePlacement === 'pinned' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlinePlacement('pinned')">{{ t('editor.editorSettingsDialog.pinned') }}</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Preview -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionPreview') }}</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="preview-layout" v-show="isSettingVisible('preview-layout')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.previewLayoutLabel') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.previewLayoutDesc') }}</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none cursor-pointer transition-colors" :class="previewLayout === 'split' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setPreviewLayout('split')">{{ t('editor.editorSettingsDialog.split') }}</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="previewLayout === 'tab' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setPreviewLayout('tab')">{{ t('editor.editorSettingsDialog.tab') }}</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Split -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionSplit') }}</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="split-lock" v-show="isSettingVisible('split-lock')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.lockRatio') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.splitLock.desc') }}</div>
              </div>
              <ToggleSwitch :model-value="splitLocked" @update:model-value="setSplitLocked" />
            </div>
            <div data-setting-id="split-ratio" v-show="isSettingVisible('split-ratio')">
              <RangeSlider
                :model-value="splitRatio"
                :min="15" :max="85" :step="1"
                :label="t('editor.editorSettingsDialog.ratio')" unit="%"
                :default-value="50"
                :snaps="[25, 50, 75]"
                @update:model-value="setSplitRatio($event)"
              />
            </div>
          </div>
        </div>
      </div>

      <!-- Appearance tab -->
      <div v-if="activeTab === 'appearance'" class="space-y-6">
        <AppearanceSettings ref="appearanceRef" />
      </div>

      <!-- Accessibility tab -->
      <div v-if="activeTab === 'accessibility'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionVision') }}</h3>
          <div class="space-y-3" data-setting-id="contrast" v-show="isSettingVisible('contrast') || isSettingVisible('focus-ring')">
            <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.contrast.label') }}</div>
            <div class="space-y-2" role="radiogroup" :aria-label="t('editor.editorSettingsDialog.si.contrast.label')">
              <label
                v-for="opt in contrastOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
                :class="{ 'border-admin-accent bg-admin-accent-soft': contrast === opt.value }"
              >
                <input
                  type="radio"
                  class="mt-0.5"
                  :checked="contrast === opt.value"
                  :value="opt.value"
                  name="admin-contrast"
                  @change="setContrast(opt.value)"
                />
                <div>
                  <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': contrast === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>

            <div class="text-sm text-admin-fg pt-2" data-setting-id="focus-ring">{{ t('editor.editorSettingsDialog.si.focusRing.label') }}</div>
            <div class="space-y-2" role="radiogroup" :aria-label="t('editor.editorSettingsDialog.si.focusRing.label')">
              <label
                v-for="opt in focusRingOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
                :class="{ 'border-admin-accent bg-admin-accent-soft': focusRing === opt.value }"
              >
                <input
                  type="radio"
                  class="mt-0.5"
                  :checked="focusRing === opt.value"
                  :value="opt.value"
                  name="admin-focus-ring"
                  @change="setFocusRing(opt.value)"
                />
                <div>
                  <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': focusRing === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>
          </div>
        </div>

        <div data-setting-id="reduce-motion" v-show="isSettingVisible('reduce-motion')">
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionMotion') }}</h3>
          <div class="space-y-3">
            <div class="text-xs text-admin-muted">
              {{ t('editor.editorSettingsDialog.motionHint') }}
            </div>
            <div class="space-y-2" role="radiogroup" :aria-label="t('editor.editorSettingsDialog.si.reduceMotion.label')">
              <label
                v-for="opt in reduceMotionOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
                :class="{ 'border-admin-accent bg-admin-accent-soft': reduceMotion === opt.value }"
              >
                <input
                  type="radio"
                  class="mt-0.5"
                  :checked="reduceMotion === opt.value"
                  :value="opt.value"
                  name="admin-reduce-motion"
                  @change="setReduceMotion(opt.value)"
                />
                <div>
                  <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': reduceMotion === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>
          </div>
        </div>

        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionKeyboard') }}</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between gap-3" data-setting-id="tab-moves-focus" v-show="isSettingVisible('tab-moves-focus')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.tabMovesFocus.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.tabMovesFocusDesc') }}</div>
              </div>
              <ToggleSwitch :model-value="tabMovesFocus" @update:model-value="setTabMovesFocus" />
            </div>
          </div>
        </div>
      </div>

      <!-- Editor tab -->
      <div v-if="activeTab === 'editor'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionCodeEditor') }}</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="word-wrap" v-show="isSettingVisible('word-wrap')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.wordWrap.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.wordWrap.desc') }}</div>
              </div>
              <ToggleSwitch :model-value="wordWrap" @update:model-value="setWordWrap" />
            </div>
            <div class="flex items-center justify-between" data-setting-id="line-numbers" v-show="isSettingVisible('line-numbers')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.lineNumbers.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.lineNumbers.desc') }}</div>
              </div>
              <ToggleSwitch :model-value="lineNumbersOn" @update:model-value="setLineNumbersOn" />
            </div>
            <div class="flex items-center justify-between gap-3" data-setting-id="tab-size" v-show="isSettingVisible('tab-size')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.tabSize.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.tabSize.desc') }}</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button v-for="n in [2, 4, 8]" :key="n"
                  class="px-3.5 py-1.5 text-xs min-w-[3rem] text-center border-none cursor-pointer transition-colors"
                  :class="[
                    tabSize === n ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
                    n !== 2 ? 'border-l border-admin-border' : '',
                  ]"
                  @click="setTabSize(n)"
                >{{ n }}</button>
              </div>
            </div>
            <div class="flex items-center justify-between" data-setting-id="show-whitespace" v-show="isSettingVisible('show-whitespace')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.showWhitespace.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.si.showWhitespace.desc') }}</div>
              </div>
              <ToggleSwitch :model-value="showWhitespace" @update:model-value="setShowWhitespace" />
            </div>
            <div class="flex items-center justify-between" data-setting-id="vim-mode" v-show="isSettingVisible('vim-mode')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.vimMode.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.vimModeDesc') }}</div>
              </div>
              <ToggleSwitch :model-value="vimModeOn" @update:model-value="setVimMode" />
            </div>
            <div class="flex items-center justify-between" data-setting-id="spell-check" v-show="isSettingVisible('spell-check')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.spellCheck.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.spellCheckDesc') }}</div>
              </div>
              <ToggleSwitch :model-value="spellCheckOn" @update:model-value="setSpellCheck" />
            </div>
            <div class="flex items-center justify-between gap-3" data-setting-id="autosave-interval" v-show="isSettingVisible('autosave-interval')">
              <div>
                <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.si.autosaveInterval.label') }}</div>
                <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.autosaveDesc') }}</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button v-for="opt in [{ ms: 500, label: t('editor.editorSettingsDialog.autosaveFast') }, { ms: 2000, label: t('editor.editorSettingsDialog.autosaveNormal') }, { ms: 5000, label: t('editor.editorSettingsDialog.autosaveRelaxed') }]"
                  :key="opt.ms"
                  class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none cursor-pointer transition-colors"
                  :class="[
                    autosaveInterval === opt.ms ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
                    opt.ms !== 500 ? 'border-l border-admin-border' : '',
                  ]"
                  @click="setAutosaveInterval(opt.ms)"
                >{{ opt.label }}</button>
              </div>
            </div>
            <div data-setting-id="font-size" v-show="isSettingVisible('font-size')">
              <RangeSlider
                :model-value="fontSize"
                :min="10" :max="24" :step="1"
                :label="t('editor.editorSettingsDialog.si.fontSize.label')" unit="px"
                :default-value="13"
                :snaps="[10, 13, 16, 20, 24]"
                @update:model-value="setFontSize($event)"
              />
            </div>
          </div>
        </div>


        <!-- Cache -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('editor.editorSettingsDialog.sectionCache') }}</h3>
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">{{ t('editor.editorSettingsDialog.previewCache') }}</div>
              <div class="text-xs text-admin-muted mt-0.5">{{ t('editor.editorSettingsDialog.previewCacheDesc') }}</div>
            </div>
            <button
              class="px-3 py-1.5 text-xs rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft hover:border-red-200 hover:text-red-500 cursor-pointer transition-colors"
              @click="emit('clear-cache')"
            >{{ t('editor.editorSettingsDialog.clearAll') }}</button>
          </div>
        </div>
      </div>
      </div><!-- /right content -->
    </div><!-- /flex split -->
  </EditorDialog>
</template>
