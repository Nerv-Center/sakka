// Happy DOM 21 gives an iframe no window unless iframe page loading is on.
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { registerPreviewFrame, forgetPreviewFrame, patchPreview, measurePreviewFrame, previewBridgeScript } from './previewBridge'

describe('opaque preview bridge', () => {
  let frame: HTMLIFrameElement
  let child: Window
  let doc: Document
  let channel: string
  beforeEach(() => {
    frame = document.createElement('iframe')
    document.body.append(frame)
    child = frame.contentWindow!
    doc = frame.contentDocument!
    channel = registerPreviewFrame(frame)
  })
  afterEach(() => { forgetPreviewFrame(frame); frame.remove(); vi.useRealTimers(); vi.restoreAllMocks() })

  function install() {
    new Function('window', 'document', 'HTMLElement', 'requestAnimationFrame', 'getComputedStyle', previewBridgeScript(channel, window.location.origin))(
      child, doc, (child as Window & typeof globalThis).HTMLElement,
      (callback: () => void) => callback(), child.getComputedStyle.bind(child),
    )
  }
  function deliver(patch: unknown, source: Window = child.parent, origin = window.location.origin, id = channel) {
    child.dispatchEvent(new MessageEvent('message', { source, origin, data: { type: 'sakka:preview-patch', channel: id, patch } }))
  }

  it('updates widths, mode, structure, styles and decoration without parent DOM access', () => {
    doc.body.innerHTML = '<div class="page-bg sakka-page"></div><main class="content-wrap sakka-content"><article class="post-body"></article></main><div class="sakka-deco-container"><div class="sakka-deco-floating"></div></div>'
    install()
    const send = vi.spyOn(child, 'postMessage').mockImplementation(() => {})
    Object.defineProperty(frame, 'contentDocument', { get() { throw new DOMException('Opaque origin', 'SecurityError') } })
    patchPreview(frame, { variables: { '--max-width': '32rem' }, mode: 'dark', bodyData: { ornaments: 'off' },
      styles: { visibility: '.site-footer {display:none}' }, background: { opacity: '0.4' }, decorations: [{ left: '27%' }], highlight: 'post-width' })
    expect(send).toHaveBeenCalledOnce()
    deliver(send.mock.calls[0]![0].patch)
    expect(doc.documentElement.style.getPropertyValue('--max-width')).toBe('32rem')
    expect(doc.documentElement.dataset.theme).toBe('dark')
    expect(doc.body.dataset.ornaments).toBe('off')
    expect(doc.getElementById('sakka-visibility')?.textContent).toContain('display:none')
    expect(doc.querySelector<HTMLElement>('.sakka-page')?.style.opacity).toBe('0.4')
    expect(doc.querySelector<HTMLElement>('.sakka-deco-floating')?.style.left).toBe('27%')
    expect(doc.querySelector('[data-sakka-hl]')?.className).toBe('post-body')
  })

  it('ignores wrong windows, origins, channels and commands outside its document controls', () => {
    install()
    const patch = { variables: { '--max-width': '99rem' } }
    deliver(patch, child)
    deliver(patch, child.parent, 'https://other.example')
    deliver(patch, child.parent, window.location.origin, 'old-document')
    deliver({ styles: { constructor: 'bad', arbitrary: 'bad' }, bodyData: { onclick: 'bad', 'x" onload': 'bad' }, variables: { color: 'red' }, highlight: 'body' })
    expect(doc.documentElement.style.getPropertyValue('--max-width')).toBe('')
    expect(doc.documentElement.style.color).toBe('')
    expect(doc.body.getAttribute('onclick')).toBeNull()
    expect(doc.head.querySelectorAll('style')).toHaveLength(0)
  })

  it('accepts bounded metrics only from the active opaque frame and matching request', async () => {
    const send = vi.spyOn(child, 'postMessage').mockImplementation(() => {})
    const result = measurePreviewFrame(frame)
    const request = send.mock.calls[0]![0]
    const metrics = { rootRem: 18, overflow: 0, columns: 3 }
    const reply = (overrides: Record<string, unknown>, source: Window = child, origin = 'null') => window.dispatchEvent(new MessageEvent('message', {
      source, origin, data: { ...request, type: 'sakka:preview-metrics', metrics, ...overrides },
    }))
    let resolved = false
    void result.then(() => { resolved = true })
    reply({}, window)
    reply({}, child, window.location.origin)
    reply({ channel: 'stale' })
    reply({ requestId: 'stale' })
    reply({ metrics: { ...metrics, rootRem: Infinity } })
    await Promise.resolve()
    expect(resolved).toBe(false)
    reply({})
    await expect(result).resolves.toEqual(metrics)
  })

  it('expires outstanding measurements after replacement or disposal', async () => {
    vi.useFakeTimers()
    const send = vi.spyOn(child, 'postMessage').mockImplementation(() => {})
    const result = measurePreviewFrame(frame)
    const request = send.mock.calls[0]![0]
    registerPreviewFrame(frame)
    window.dispatchEvent(new MessageEvent('message', { source: child, origin: 'null', data: { ...request, type: 'sakka:preview-metrics', metrics: { rootRem: 16, overflow: 0, columns: 2 } } }))
    await vi.advanceTimersByTimeAsync(1500)
    await expect(result).resolves.toBeNull()
    forgetPreviewFrame(frame)
    await expect(measurePreviewFrame(frame)).resolves.toBeNull()
  })
})
