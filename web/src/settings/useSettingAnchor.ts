import { inject, onBeforeUnmount, watch, type Ref } from 'vue'
import { routeLocationKey } from 'vue-router'

/** Wait for async section content before focusing a bookmarked/search result. */
export function useSettingAnchor(root: Ref<HTMLElement | null>) {
  const route = inject(routeLocationKey, undefined)
  if (!route) return
  let observer: MutationObserver | undefined
  let timer: ReturnType<typeof setTimeout> | undefined
  let highlighted: HTMLElement | undefined
  const clear = () => {
    observer?.disconnect()
    clearTimeout(timer)
    highlighted?.classList.remove('setting-highlight')
  }
  watch([() => route.fullPath, root], () => {
    clear()
    if (!root.value || !route.hash) return
    let id: string
    try { id = decodeURIComponent(route.hash.slice(1)) } catch { return }
    const highlight = () => {
      const el = root.value?.dataset.settingId === id ? root.value
        : Array.from(root.value?.querySelectorAll<HTMLElement>('[data-setting-id]') ?? [])
          .find(el => el.dataset.settingId === id)
      if (!el) return false
      observer?.disconnect()
      el.scrollIntoView({ block: 'center', behavior: 'smooth' })
      el.classList.add('setting-highlight')
      highlighted = el
      timer = setTimeout(() => el.classList.remove('setting-highlight'), 2000)
      return true
    }
    if (!highlight()) {
      observer = new MutationObserver(highlight)
      observer.observe(root.value, { childList: true, subtree: true })
    }
  }, { immediate: true, flush: 'post' })
  onBeforeUnmount(clear)
}
