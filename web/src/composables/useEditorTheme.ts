import { ref, computed, type ComputedRef, type Ref } from 'vue'
import { useAdminTheme } from './useAdminTheme'
import { STORAGE_KEYS } from '@/utils/storage-keys'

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
