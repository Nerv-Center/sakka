import { describe, it, expect } from 'vitest'
import { computed, ref } from 'vue'
import { useThemeVars } from './useThemeVars'

// Regression: the editor preview must pin its colour mode explicitly. In light
// mode it used to *unset* data-theme, so the iframe fell through to the OS
// prefers-color-scheme:dark (dark --code-bg) while the editor injects light-mode
// vars (dark --fg) — reading as black-on-black code. syncPreviewMode now sets
// data-theme="light" explicitly.
describe('useThemeVars — syncPreviewMode pins the preview mode', () => {
  function setup(mode: 'light' | 'dark') {
    const iframe = document.createElement('iframe')
    document.body.appendChild(iframe)
    const editMode = ref<'light' | 'dark'>(mode)
    const tv = useThemeVars(computed(() => false), editMode, computed(() => iframe))
    return { iframe, editMode, tv }
  }

  it('sets data-theme="light" explicitly in light mode (never unset)', () => {
    const { iframe, tv } = setup('light')
    tv.syncPreviewMode()
    expect(iframe.contentDocument!.documentElement.getAttribute('data-theme')).toBe('light')
  })

  it('sets data-theme="dark" in dark mode', () => {
    const { iframe, tv } = setup('dark')
    tv.syncPreviewMode()
    expect(iframe.contentDocument!.documentElement.getAttribute('data-theme')).toBe('dark')
  })

  it('quotes cssString vars on preview injection but leaves others raw', () => {
    const { iframe, tv } = setup('light')
    tv.cssStrings.value = new Set(['ornament'])
    tv.injectCssVar('ornament', '# ')
    tv.injectCssVar('accent', '#fff')
    const root = iframe.contentDocument!.documentElement
    // A cssString glyph must be quoted so `content: var(--ornament)` is valid.
    expect(root.style.getPropertyValue('--ornament')).toBe('"# "')
    expect(root.style.getPropertyValue('--accent')).toBe('#fff')
  })
})
