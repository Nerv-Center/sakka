import { ref } from 'vue'

/** Shared proxy preview logic for iframes that load the real site. */
export function useProxyPreview() {
  const previewRef = ref<HTMLIFrameElement | null>(null)
  const previewSrc = import.meta.env.DEV ? '/_preview/' : '/'

  /** Hide admin bar + reader settings inside the iframe. */
  function hideAdminBar() {
    try {
      const doc = previewRef.value?.contentDocument
      if (!doc) return
      for (const el of doc.querySelectorAll(
        '[id^="sakka-bar"], [id="reader-settings-btn"], [id="reader-settings-popover"]'
      )) {
        ;(el as HTMLElement).style.display = 'none'
      }
    } catch {
      /* cross-origin in production — admin bar hidden by the JS check */
    }
  }

  /** Called on iframe load — hides admin bar. Override `onLoad` for extra work. */
  function onPreviewLoad() {
    hideAdminBar()
  }

  /** Reload the iframe and run a callback + hideAdminBar after load. */
  function refreshPreview(afterLoad?: () => void) {
    const iframe = previewRef.value
    if (!iframe) return
    const src = iframe.src
    iframe.src = src
    iframe.addEventListener(
      'load',
      () => {
        if (afterLoad) afterLoad()
        hideAdminBar()
      },
      { once: true }
    )
  }

  return {
    previewRef,
    previewSrc,
    hideAdminBar,
    onPreviewLoad,
    refreshPreview,
  }
}
