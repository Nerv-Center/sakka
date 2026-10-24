// Happy DOM 21 gives an iframe no window unless iframe page loading is on.
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { describe, it, expect, vi, afterEach } from 'vitest'
import { computed, ref } from 'vue'
import { useThemeVars } from './useThemeVars'
import { registerPreviewFrame } from './previewBridge'

// Regression: the editor preview must pin its colour mode explicitly. In light
// mode it used to *unset* data-theme, so the iframe fell through to the OS
// prefers-color-scheme:dark (dark --code-bg) while the editor injects light-mode
// vars (dark --fg) — reading as black-on-black code. syncPreviewMode now sets
// data-theme="light" explicitly.
describe('useThemeVars — syncPreviewMode pins the preview mode', () => {
  afterEach(() => { document.body.innerHTML = ''; vi.restoreAllMocks() })
  function setup(mode: 'light' | 'dark') {
    const iframe = document.createElement('iframe')
    document.body.appendChild(iframe)
    registerPreviewFrame(iframe)
    const send = vi.spyOn(iframe.contentWindow!, 'postMessage').mockImplementation(() => {})
    Object.defineProperty(iframe, 'contentDocument', { get() { throw new DOMException('Opaque origin', 'SecurityError') } })
    const editMode = ref<'light' | 'dark'>(mode)
    const tv = useThemeVars(computed(() => false), editMode, computed(() => iframe))
    return { send, editMode, tv }
  }

  it('sets data-theme="light" explicitly in light mode (never unset)', () => {
    const { send, tv } = setup('light')
    tv.syncPreviewMode()
    expect(send.mock.calls[0]![0].patch.mode).toBe('light')
  })

  it('sets data-theme="dark" in dark mode', () => {
    const { send, tv } = setup('dark')
    tv.syncPreviewMode()
    expect(send.mock.calls[0]![0].patch.mode).toBe('dark')
  })

  it('quotes cssString vars on preview injection but leaves others raw', () => {
    const { send, tv } = setup('light')
    tv.cssStrings.value = new Set(['ornament'])
    tv.injectCssVar('ornament', '# ')
    tv.injectCssVar('accent', '#fff')
    // A cssString glyph must be quoted so `content: var(--ornament)` is valid.
    expect(send.mock.calls[0]![0].patch.variables['--ornament']).toBe('"# "')
    expect(send.mock.calls[1]![0].patch.variables['--accent']).toBe('#fff')
  })

  it('sends a whole palette in one message', () => {
    const { send, tv } = setup('light')
    tv.loadContent(':root { --accent: #123456; --bg: #ffffff; }')
    send.mockClear()
    tv.injectAllVars()
    expect(send).toHaveBeenCalledOnce()
    expect(send.mock.calls[0]![0].patch.variables).toMatchObject({ '--accent': '#123456', '--bg': '#ffffff' })
  })
})
