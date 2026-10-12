import { computed, ref, useId, watch } from 'vue'

/** Keyboard focus within a listbox. Selection and popup lifetime belong to its caller. */
export function useListboxNavigation<T>(items: () => readonly T[], label: (item: T) => string) {
  const listId = useId()
  const listEl = ref<HTMLElement | null>(null)
  const activeIndex = ref(-1)
  const optionId = (index: number) => `${listId}-option-${index}`
  const activeId = computed(() => items()[activeIndex.value] === undefined ? undefined : optionId(activeIndex.value))
  let prefix = ''
  let lastTyped = 0

  function _resetNavigation() {
    activeIndex.value = -1
    prefix = ''
    lastTyped = 0
  }

  // A filter or async refresh starts a new navigation session.
  watch(items, _resetNavigation, { flush: 'sync' })
  watch(activeIndex, () => {
    if (activeId.value) {
      listEl.value?.querySelector<HTMLElement>(`[id="${activeId.value}"]`)?.scrollIntoView?.({ block: 'nearest' })
    }
  }, { flush: 'post' })

  function _handleNavigation(event: KeyboardEvent, editable = false): boolean {
    if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return false
    const choices = items()
    if (!choices.length) return false
    if (event.key === 'ArrowDown') activeIndex.value = Math.min(activeIndex.value + 1, choices.length - 1)
    else if (event.key === 'ArrowUp') activeIndex.value = activeIndex.value < 0 ? choices.length - 1 : Math.max(activeIndex.value - 1, 0)
    else if (!editable && event.key === 'Home') activeIndex.value = 0
    else if (!editable && event.key === 'End') activeIndex.value = choices.length - 1
    else if (!editable && event.key.length === 1 && event.key !== ' ') {
      const now = Date.now()
      prefix = now - lastTyped > 700 ? event.key : prefix + event.key
      lastTyped = now
      const search = /^([\s\S])\1*$/u.test(prefix) ? event.key : prefix
      const start = search.length === 1 ? activeIndex.value + 1 : Math.max(activeIndex.value, 0)
      for (let offset = 0; offset < choices.length; offset++) {
        const index = (start + offset) % choices.length
        if (label(choices[index]!).toLocaleLowerCase().startsWith(search.toLocaleLowerCase())) {
          activeIndex.value = index
          break
        }
      }
    } else return false
    event.preventDefault()
    return true
  }

  return { listId, listEl, activeIndex, activeId, optionId, _handleNavigation, _resetNavigation }
}
