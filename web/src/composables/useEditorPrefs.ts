// web/src/composables/useEditorPrefs.ts
/**
 * Editor UI preferences (layout, code-editor behavior) — extracted verbatim
 * from EditorSettingsDialog.vue's own persistence logic so the dialog, the
 * full editor-settings page (EditorSettingsPage.vue), and the future quick
 * popover all read/write the exact same state.
 *
 * Module-level singleton (same pattern as useAdminTheme / useEditorTheme):
 * refs live at module scope, seeded synchronously from localStorage on
 * import so the first paint never flashes defaults. `load()` re-syncs from
 * localStorage and then pulls the API-authoritative copy, exactly like the
 * dialog's old onMounted — every consumer (dialog, page, popover) calls it
 * from their own onMounted so reopening any of them re-syncs against the
 * latest state instead of relying on a single app-boot-time fetch.
 */
import { ref } from 'vue'
import { getUserPreferences, updateUserPreferences } from '@/api/client'
import { STORAGE_KEYS } from '@/utils/storage-keys'

export type OutlineSide = 'left' | 'right'
export type OutlinePlacement = 'inline' | 'floating' | 'pinned'
export type PreviewLayoutMode = 'split' | 'tab'

// --- Module-level singleton state ---
const outlineSide = ref<OutlineSide>('right')
const outlinePlacement = ref<OutlinePlacement>('inline')
const splitLocked = ref(false)
const splitRatio = ref(50)
const previewLayout = ref<PreviewLayoutMode>('split')
const wordWrap = ref(false)
const fontSize = ref(13)
const lineNumbersOn = ref(true)
const tabSize = ref(4)
const showWhitespace = ref(false)
const tabMovesFocus = ref(false)
const vimModeOn = ref(false)
const spellCheckOn = ref(false)
const autosaveInterval = ref(2000)

// Key mapping: localStorage key → preference key (same names for simplicity).
// Verbatim from EditorSettingsDialog.vue's old PREF_KEYS map.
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
  outlineSide.value = (prefs['sidebar-side'] as OutlineSide) || 'right'
  outlinePlacement.value = (prefs['sidebar-mode'] === 'floating' || prefs['sidebar-mode'] === 'pinned' ? prefs['sidebar-mode'] : 'inline') as OutlinePlacement
  splitLocked.value = prefs['split-locked'] === '1'
  splitRatio.value = parseFloat(prefs['split-ratio'] ?? '50')
  previewLayout.value = (prefs['preview-layout'] as PreviewLayoutMode) || 'split'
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

function loadFromLocalStorageSync() {
  if (typeof localStorage === 'undefined') return
  const local: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) local[prefKey] = val
  }
  loadFromMap(local)
}
// Seed immediately at module load — fast, synchronous, no flash. Mirrors
// useAdminTheme's ref<T>(loadX()) pattern.
loadFromLocalStorageSync()

// --- Change notification (replaces the dialog's old emit('change')) ---
const changeListeners = new Set<() => void>()
function notifyChange() {
  for (const cb of changeListeners) cb()
}

/**
 * Register a callback fired whenever a preference changes — locally via
 * set() or overridden from the API via load(). Returns an unsubscribe
 * function. Replaces the dialog's old `emit('change')` -> EditorPage's
 * syncSettings with a consumer-agnostic pub/sub so the page, the dialog,
 * and the future quick popover can all subscribe without a
 * component-to-component prop/emit chain.
 */
function onChange(cb: () => void): () => void {
  changeListeners.add(cb)
  return () => changeListeners.delete(cb)
}

// --- Debounced API persistence (verbatim from the dialog's set/saveToApi) ---
let saveTimer: ReturnType<typeof setTimeout> | null = null

function set(key: string, value: string) {
  // Write to localStorage immediately (fast local cache)
  localStorage.setItem(key, value)
  notifyChange()

  // Debounce API save (batch rapid changes like slider drags)
  if (saveTimer) clearTimeout(saveTimer)
  saveTimer = setTimeout(saveToApi, 500)
}

function saveToApi() {
  saveTimer = null
  const prefs: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) prefs[prefKey] = val
  }
  updateUserPreferences(prefs).catch((e) => { console.warn('Failed to save preferences:', e) })
}

/**
 * Mount-time load: localStorage first (fast, sync), then API-authoritative
 * override + sync-back to localStorage. Verbatim from the dialog's old
 * onMounted. Every consumer calls this from its own onMounted (the dialog,
 * the editor settings page, and eventually the quick popover) so reopening
 * any settings surface re-syncs against the latest API state.
 */
async function load(): Promise<void> {
  loadFromLocalStorageSync()
  try {
    const { preferences } = await getUserPreferences()
    if (saveTimer) {
      // A set() call still has a debounced write in flight (e.g. the
      // popover closed and reopened inside the 500ms window) — this
      // response reflects pre-edit server state. Applying it now would
      // both stomp the reactive refs and, worse, overwrite localStorage
      // with the stale value moments before saveToApi() reads localStorage
      // to build its PATCH body, silently discarding the user's own
      // pending edit. Local state is newer, so leave it alone; the
      // already-scheduled saveToApi() will flush it on its own.
      return
    }
    if (Object.keys(preferences).length > 0) {
      loadFromMap(preferences)
      // Sync API values back to localStorage
      for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
        if (preferences[prefKey]) localStorage.setItem(lsKey, preferences[prefKey])
      }
      notifyChange()
    }
  } catch {
    // API unavailable — localStorage values are fine
  }
}

function setOutlineSide(side: OutlineSide) { outlineSide.value = side; set(STORAGE_KEYS.SIDEBAR_SIDE, side) }
function setOutlinePlacement(p: OutlinePlacement) { outlinePlacement.value = p; set(STORAGE_KEYS.SIDEBAR_MODE, p) }
function setSplitLocked(locked: boolean) { splitLocked.value = locked; set(STORAGE_KEYS.EDITOR_SPLIT_LOCKED, locked ? '1' : '0') }
function setSplitRatio(ratio: number) { splitRatio.value = Math.max(15, Math.min(85, ratio)); set(STORAGE_KEYS.EDITOR_SPLIT, String(splitRatio.value)) }
function setPreviewLayout(layout: PreviewLayoutMode) { previewLayout.value = layout; set(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, layout) }
function setWordWrap(wrap: boolean) { wordWrap.value = wrap; set(STORAGE_KEYS.EDITOR_WORDWRAP, wrap ? '1' : '0') }
function setFontSize(size: number) { fontSize.value = Math.max(10, Math.min(24, size)); set(STORAGE_KEYS.EDITOR_FONTSIZE, String(fontSize.value)) }
function setLineNumbersOn(on: boolean) { lineNumbersOn.value = on; set(STORAGE_KEYS.EDITOR_LINE_NUMBERS, on ? '1' : '0') }
function setTabSize(n: number) { tabSize.value = n; set(STORAGE_KEYS.EDITOR_TAB_SIZE, String(n)) }
function setShowWhitespace(on: boolean) { showWhitespace.value = on; set(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE, on ? '1' : '0') }
function setTabMovesFocus(on: boolean) { tabMovesFocus.value = on; set(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS, on ? '1' : '0') }
function setVimMode(on: boolean) { vimModeOn.value = on; set(STORAGE_KEYS.EDITOR_VIM_MODE, on ? '1' : '0') }
function setSpellCheck(on: boolean) { spellCheckOn.value = on; set(STORAGE_KEYS.EDITOR_SPELL_CHECK, on ? '1' : '0') }
function setAutosaveInterval(ms: number) { autosaveInterval.value = ms; set(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL, String(ms)) }

export function useEditorPrefs() {
  return {
    outlineSide, outlinePlacement, splitLocked, splitRatio, previewLayout,
    wordWrap, fontSize, lineNumbersOn, tabSize, showWhitespace, tabMovesFocus,
    vimModeOn, spellCheckOn, autosaveInterval,
    setOutlineSide, setOutlinePlacement, setSplitLocked, setSplitRatio, setPreviewLayout,
    setWordWrap, setFontSize, setLineNumbersOn, setTabSize, setShowWhitespace,
    setTabMovesFocus, setVimMode, setSpellCheck, setAutosaveInterval,
    load, onChange,
  }
}
