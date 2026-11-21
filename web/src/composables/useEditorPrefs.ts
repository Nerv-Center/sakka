// web/src/composables/useEditorPrefs.ts
/**
 * Editor UI preferences (layout, code-editor behavior) — extracted verbatim
 * from EditorSettingsDialog.vue's own persistence logic so the dialog, the
 * full editor-settings page (UserSettingsPage.vue), and the future quick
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
import { ref, type Ref } from 'vue'
import { getUserPreferences } from '@/api/client'
import {
  PreferenceWriteSupersededError,
  hasPendingUserPreferences,
  markUserPreferenceEdited,
  queueUserPreferencePatch,
  userPreferenceRevision,
} from '@/settings/userPreferenceWriter'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import type { PasteMode } from '@/editor/visual/editor-host'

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
const pasteMode = ref<PasteMode>('formatted')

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
  [STORAGE_KEYS.EDITOR_PASTE_MODE]: 'paste-mode',
} as const

interface PreferenceBinding {
  storageKey: keyof typeof PREF_KEYS
  prefKey: string
  target: Ref<unknown>
  parse: (prefs: Record<string, string>) => unknown
}

const bindings: PreferenceBinding[] = [
  { storageKey: STORAGE_KEYS.SIDEBAR_SIDE, prefKey: 'sidebar-side', target: outlineSide as Ref<unknown>, parse: prefs => (prefs['sidebar-side'] as OutlineSide) || 'right' },
  { storageKey: STORAGE_KEYS.SIDEBAR_MODE, prefKey: 'sidebar-mode', target: outlinePlacement as Ref<unknown>, parse: prefs => (prefs['sidebar-mode'] === 'floating' || prefs['sidebar-mode'] === 'pinned' ? prefs['sidebar-mode'] : 'inline') as OutlinePlacement },
  { storageKey: STORAGE_KEYS.EDITOR_SPLIT_LOCKED, prefKey: 'split-locked', target: splitLocked as Ref<unknown>, parse: prefs => prefs['split-locked'] === '1' },
  { storageKey: STORAGE_KEYS.EDITOR_SPLIT, prefKey: 'split-ratio', target: splitRatio as Ref<unknown>, parse: prefs => parseFloat(prefs['split-ratio'] ?? '50') },
  { storageKey: STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, prefKey: 'preview-layout', target: previewLayout as Ref<unknown>, parse: prefs => (prefs['preview-layout'] as PreviewLayoutMode) || 'split' },
  { storageKey: STORAGE_KEYS.EDITOR_WORDWRAP, prefKey: 'word-wrap', target: wordWrap as Ref<unknown>, parse: prefs => prefs['word-wrap'] === '1' },
  { storageKey: STORAGE_KEYS.EDITOR_FONTSIZE, prefKey: 'font-size', target: fontSize as Ref<unknown>, parse: prefs => parseInt(prefs['font-size'] ?? '13', 10) },
  { storageKey: STORAGE_KEYS.EDITOR_LINE_NUMBERS, prefKey: 'line-numbers', target: lineNumbersOn as Ref<unknown>, parse: prefs => prefs['line-numbers'] !== '0' },
  { storageKey: STORAGE_KEYS.EDITOR_TAB_SIZE, prefKey: 'tab-size', target: tabSize as Ref<unknown>, parse: prefs => parseInt(prefs['tab-size'] ?? '4', 10) },
  { storageKey: STORAGE_KEYS.EDITOR_SHOW_WHITESPACE, prefKey: 'show-whitespace', target: showWhitespace as Ref<unknown>, parse: prefs => prefs['show-whitespace'] === '1' },
  { storageKey: STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS, prefKey: 'tab-moves-focus', target: tabMovesFocus as Ref<unknown>, parse: prefs => prefs['tab-moves-focus'] === '1' },
  { storageKey: STORAGE_KEYS.EDITOR_VIM_MODE, prefKey: 'vim-mode', target: vimModeOn as Ref<unknown>, parse: prefs => prefs['vim-mode'] === '1' },
  { storageKey: STORAGE_KEYS.EDITOR_SPELL_CHECK, prefKey: 'spell-check', target: spellCheckOn as Ref<unknown>, parse: prefs => prefs['spell-check'] === '1' },
  { storageKey: STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL, prefKey: 'autosave-interval', target: autosaveInterval as Ref<unknown>, parse: prefs => parseInt(prefs['autosave-interval'] ?? '2000', 10) },
  { storageKey: STORAGE_KEYS.EDITOR_PASTE_MODE, prefKey: 'paste-mode', target: pasteMode as Ref<unknown>, parse: prefs => prefs['paste-mode'] === 'plain' ? 'plain' : 'formatted' },
]

interface ConfirmedPreference { value: unknown; stored: string | null }
const confirmedByKey = new Map<keyof typeof PREF_KEYS, ConfirmedPreference>()

function applyPreferences(
  prefs: Record<string, string>,
  shouldApply: (binding: PreferenceBinding) => boolean = () => true,
  syncStorage = false,
) {
  let changed = false
  for (const binding of bindings) {
    if (!shouldApply(binding)) continue
    binding.target.value = binding.parse(prefs)
    const raw = prefs[binding.prefKey] ?? null
    if (syncStorage) {
      if (raw === null) localStorage.removeItem(binding.storageKey)
      else localStorage.setItem(binding.storageKey, raw)
    }
    confirmedByKey.set(binding.storageKey, {
      value: binding.target.value,
      stored: syncStorage ? raw : localStorage.getItem(binding.storageKey),
    })
    changed = true
  }
  return changed
}

function loadFromLocalStorageSync() {
  if (typeof localStorage === 'undefined') return
  const local: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) local[prefKey] = val
  }
  applyPreferences(local, binding => !hasPendingUserPreferences([binding.prefKey]))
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
 * function. Replaces the dialog's old `emit('change')` -> usePostEditor's
 * syncSettings with a consumer-agnostic pub/sub so the page, the dialog,
 * and the future quick popover can all subscribe without a
 * component-to-component prop/emit chain.
 */
function onChange(cb: () => void): () => void {
  changeListeners.add(cb)
  return () => changeListeners.delete(cb)
}

function persist<T>(target: Ref<T>, storageKey: keyof typeof PREF_KEYS, next: T, value: string): Promise<void> {
  if (!confirmedByKey.has(storageKey)) {
    confirmedByKey.set(storageKey, { value: target.value, stored: localStorage.getItem(storageKey) })
  }
  target.value = next
  localStorage.setItem(storageKey, value)
  notifyChange()

  const result = queueUserPreferencePatch(PREF_KEYS[storageKey], value)
  void result.then(
    () => { confirmedByKey.set(storageKey, { value: next, stored: value }) },
    (error: unknown) => {
      // A later edit owns the current state and will settle independently.
      if (!Object.is(target.value, next)) return
      const confirmed = confirmedByKey.get(storageKey)!
      target.value = confirmed.value as T
      if (confirmed.stored === null) localStorage.removeItem(storageKey)
      else localStorage.setItem(storageKey, confirmed.stored)
      notifyChange()
      if (!(error instanceof PreferenceWriteSupersededError)) {
        console.warn('Failed to save preference:', error)
      }
    },
  )
  return result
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
  const hydration = new Map(bindings.map(binding => [binding.prefKey, {
    revision: userPreferenceRevision(binding.prefKey),
    pending: hasPendingUserPreferences([binding.prefKey]),
  }]))
  try {
    const { preferences } = await getUserPreferences()
    if (Object.keys(preferences).length > 0) {
      const changed = applyPreferences(preferences, (binding) => {
        const start = hydration.get(binding.prefKey)!
        return !start.pending && userPreferenceRevision(binding.prefKey) === start.revision
      }, true)
      if (changed) notifyChange()
    }
  } catch {
    // API unavailable — localStorage values are fine
  }
}

function setOutlineSide(side: OutlineSide) { return persist(outlineSide, STORAGE_KEYS.SIDEBAR_SIDE, side, side) }
function setOutlinePlacement(p: OutlinePlacement) { return persist(outlinePlacement, STORAGE_KEYS.SIDEBAR_MODE, p, p) }
function setSplitLocked(locked: boolean) { return persist(splitLocked, STORAGE_KEYS.EDITOR_SPLIT_LOCKED, locked, locked ? '1' : '0') }
function previewSplitRatio(ratio: number) {
  const next = Math.max(15, Math.min(85, ratio))
  markUserPreferenceEdited(PREF_KEYS[STORAGE_KEYS.EDITOR_SPLIT])
  splitRatio.value = next
  localStorage.setItem(STORAGE_KEYS.EDITOR_SPLIT, String(next))
  notifyChange()
}
function setSplitRatio(ratio: number) {
  const next = Math.max(15, Math.min(85, ratio))
  return persist(splitRatio, STORAGE_KEYS.EDITOR_SPLIT, next, String(next))
}
function setPreviewLayout(layout: PreviewLayoutMode) { return persist(previewLayout, STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, layout, layout) }
function setWordWrap(wrap: boolean) { return persist(wordWrap, STORAGE_KEYS.EDITOR_WORDWRAP, wrap, wrap ? '1' : '0') }
function previewFontSize(size: number) {
  const next = Math.max(10, Math.min(24, size))
  markUserPreferenceEdited(PREF_KEYS[STORAGE_KEYS.EDITOR_FONTSIZE])
  fontSize.value = next
  localStorage.setItem(STORAGE_KEYS.EDITOR_FONTSIZE, String(next))
  notifyChange()
}
function setFontSize(size: number) {
  const next = Math.max(10, Math.min(24, size))
  return persist(fontSize, STORAGE_KEYS.EDITOR_FONTSIZE, next, String(next))
}
function setLineNumbersOn(on: boolean) { return persist(lineNumbersOn, STORAGE_KEYS.EDITOR_LINE_NUMBERS, on, on ? '1' : '0') }
function setTabSize(n: number) { return persist(tabSize, STORAGE_KEYS.EDITOR_TAB_SIZE, n, String(n)) }
function setShowWhitespace(on: boolean) { return persist(showWhitespace, STORAGE_KEYS.EDITOR_SHOW_WHITESPACE, on, on ? '1' : '0') }
function setTabMovesFocus(on: boolean) { return persist(tabMovesFocus, STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS, on, on ? '1' : '0') }
function setVimMode(on: boolean) { return persist(vimModeOn, STORAGE_KEYS.EDITOR_VIM_MODE, on, on ? '1' : '0') }
function setSpellCheck(on: boolean) { return persist(spellCheckOn, STORAGE_KEYS.EDITOR_SPELL_CHECK, on, on ? '1' : '0') }
function setAutosaveInterval(ms: number) { return persist(autosaveInterval, STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL, ms, String(ms)) }
function setPasteMode(mode: PasteMode) { return persist(pasteMode, STORAGE_KEYS.EDITOR_PASTE_MODE, mode, mode) }

export function useEditorPrefs() {
  return {
    outlineSide, outlinePlacement, splitLocked, splitRatio, previewLayout,
    wordWrap, fontSize, lineNumbersOn, tabSize, showWhitespace, tabMovesFocus,
    vimModeOn, spellCheckOn, autosaveInterval, pasteMode,
    setOutlineSide, setOutlinePlacement, setSplitLocked, previewSplitRatio, setSplitRatio, setPreviewLayout,
    setWordWrap, previewFontSize, setFontSize, setLineNumbersOn, setTabSize, setShowWhitespace,
    setTabMovesFocus, setVimMode, setSpellCheck, setAutosaveInterval, setPasteMode,
    load, onChange,
  }
}
