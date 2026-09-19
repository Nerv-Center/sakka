import { ref, computed, type ComputedRef, type Ref } from 'vue'
import { useAdminTheme } from './useAdminTheme'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { getUserPreferences } from '@/api/client'
import {
  PreferenceWriteSupersededError,
  hasPendingUserPreferences,
  queueUserPreferencePatch,
  userPreferenceRevision,
} from '@/settings/userPreferenceWriter'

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
let confirmedOverride: { value: EditorThemeOverride; stored: string | null } | null = null

function loadOverride(): EditorThemeOverride {
  if (typeof localStorage === 'undefined') return 'auto'
  const raw = localStorage.getItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE)
  if (raw === 'light' || raw === 'dark' || raw === 'auto') return raw
  return 'auto'
}

/**
 * Pull the saved editor-theme override from the backend and apply it
 * if newer. Silently swallows errors when the user isn't logged in.
 */
export async function syncEditorThemeFromApi(): Promise<void> {
  const revision = userPreferenceRevision(STORAGE_KEYS.EDITOR_THEME_OVERRIDE)
  const pending = hasPendingUserPreferences([STORAGE_KEYS.EDITOR_THEME_OVERRIDE])
  let payload: { preferences: Record<string, string> }
  try {
    payload = await getUserPreferences()
  } catch {
    return
  }
  const apiOverride = payload?.preferences?.[STORAGE_KEYS.EDITOR_THEME_OVERRIDE]
  if (!apiOverride) return
  if (apiOverride !== 'auto' && apiOverride !== 'light' && apiOverride !== 'dark') return
  if (pending || userPreferenceRevision(STORAGE_KEYS.EDITOR_THEME_OVERRIDE) !== revision) return
  if (apiOverride === override.value) return

  override.value = apiOverride
  localStorage.setItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE, apiOverride)
  confirmedOverride = { value: apiOverride, stored: apiOverride }
}

export interface UseEditorTheme {
  override: Ref<EditorThemeOverride>
  /** The actual editor theme after applying the override. */
  editorMode: ComputedRef<'light' | 'dark'>
  setOverride: (v: EditorThemeOverride) => Promise<void>
}

export function useEditorTheme(): UseEditorTheme {
  const { resolvedMode } = useAdminTheme()

  const editorMode = computed<'light' | 'dark'>(() => {
    if (override.value === 'auto') return resolvedMode.value
    return override.value
  })

  function setOverride(v: EditorThemeOverride) {
    if (!confirmedOverride) {
      confirmedOverride = {
        value: override.value,
        stored: typeof localStorage === 'undefined'
          ? null
          : localStorage.getItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE),
      }
    }
    override.value = v
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE, v)
    }
    const result = queueUserPreferencePatch(STORAGE_KEYS.EDITOR_THEME_OVERRIDE, v)
    void result.then(
      () => { confirmedOverride = { value: v, stored: v } },
      (error: unknown) => {
        if (override.value !== v) return
        override.value = confirmedOverride!.value
        if (typeof localStorage !== 'undefined') {
          if (confirmedOverride!.stored === null) localStorage.removeItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE)
          else localStorage.setItem(STORAGE_KEYS.EDITOR_THEME_OVERRIDE, confirmedOverride!.stored)
        }
        if (!(error instanceof PreferenceWriteSupersededError)) {
          console.warn('[useEditorTheme] failed to save preference:', error)
        }
      },
    )
    return result
  }

  return { override, editorMode, setOverride }
}
