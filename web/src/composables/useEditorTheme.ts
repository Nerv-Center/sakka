import { ref, computed, watch, type ComputedRef, type Ref } from 'vue'
import { useAdminTheme } from './useAdminTheme'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { getUserPreferences, updateUserPreferences } from '@/api/client'

/**
 * Editor (CodeMirror) theme override.
 *  - 'auto'  — follow the resolved admin theme mode (default)
 *  - 'light' — force light editor theme regardless of app theme
 *  - 'dark'  — force dark editor theme regardless of app theme
 *
 * Independent from the admin theme so users can keep the chrome light
 * while coding in dark (or vice versa). Common in VS Code, JetBrains,
 * Obsidian.
 */
export type EditorThemeOverride = 'auto' | 'light' | 'dark'

const override = ref<EditorThemeOverride>(loadOverride())

function loadOverride(): EditorThemeOverride {
  if (typeof localStorage === 'undefined') return 'auto'
  const raw = localStorage.getItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE)
  if (raw === 'light' || raw === 'dark' || raw === 'auto') return raw
  return 'auto'
}

// --- Backend persistence (same shape as useAdminTheme) ---

let apiSaveTimer: ReturnType<typeof setTimeout> | null = null
let suppressApiSave = false

function queueApiSave() {
  if (suppressApiSave) return
  if (typeof localStorage === 'undefined') return
  if (apiSaveTimer) clearTimeout(apiSaveTimer)
  apiSaveTimer = setTimeout(() => {
    const val = localStorage.getItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE)
    if (val === null) return
    updateUserPreferences({ [STORAGE_KEYS.EDITOR_THEME_OVERRIDE]: val }).catch((e) => {
      console.warn('[useEditorTheme] failed to save preference:', e)
    })
  }, 500)
}

// flush:'sync' so the watcher runs inside syncEditorThemeFromApi's
// suppression window — otherwise we'd write the value we just fetched
// back to the API on the next microtask.
watch(override, () => { queueApiSave() }, { flush: 'sync' })

/**
 * Pull the saved editor-theme override from the backend and apply it
 * if newer. Silently swallows errors when the user isn't logged in.
 */
export async function syncEditorThemeFromApi(): Promise<void> {
  let payload: { preferences: Record<string, string> }
  try {
    payload = await getUserPreferences()
  } catch {
    return
  }
  const apiOverride = payload?.preferences?.[STORAGE_KEYS.EDITOR_THEME_OVERRIDE]
  if (!apiOverride) return
  if (apiOverride !== 'auto' && apiOverride !== 'light' && apiOverride !== 'dark') return
  if (apiOverride === override.value) return

  suppressApiSave = true
  try {
    override.value = apiOverride
    localStorage.setItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE, apiOverride)
  } finally {
    suppressApiSave = false
  }
}

export interface UseEditorTheme {
  override: Ref<EditorThemeOverride>
  /** The actual editor theme after applying the override. */
  editorMode: ComputedRef<'light' | 'dark'>
  setOverride: (v: EditorThemeOverride) => void
}

export function useEditorTheme(): UseEditorTheme {
  const { resolvedMode } = useAdminTheme()

  const editorMode = computed<'light' | 'dark'>(() => {
    if (override.value === 'auto') return resolvedMode.value
    return override.value
  })

  function setOverride(v: EditorThemeOverride) {
    override.value = v
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE, v)
    }
  }

  return { override, editorMode, setOverride }
}
