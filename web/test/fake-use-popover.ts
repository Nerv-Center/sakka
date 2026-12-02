import { onBeforeUnmount, onMounted, ref, shallowRef, toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import type { Mock } from 'vitest'
import type { PopoverController, PopoverOptions } from 'mood-web'

/** The fake controller, with a count of reposition() calls. */
export interface FakePopoverController extends PopoverController {
  repositions: number
}

/**
 * A stand-in for mood-web's usePopover in happy-dom unit tests, which have no
 * popover API. Like the real one, open() fires `beforetoggle` on the panel
 * before the state changes, onToggle reports every change, and unmounting an
 * open popover reports the close. A click on the trigger toggles it, as the
 * browser does for a popover's invoker, and `data-state` on the panel and
 * `aria-expanded` on the trigger follow the state, as the library sets them.
 */
export function fakeUsePopover() {
  return (panel: Ref<HTMLElement | null>, trigger: Ref<HTMLElement | null>, options: MaybeRefOrGetter<PopoverOptions | undefined> = {}) => {
    const controller = shallowRef<FakePopoverController | null>(null)
    const isOpen = ref(false)
    const set = (open: boolean) => {
      if (isOpen.value === open) return
      panel.value?.dispatchEvent(Object.assign(new Event('beforetoggle'), { oldState: open ? 'closed' : 'open', newState: open ? 'open' : 'closed' }))
      isOpen.value = open
      mark()
      toValue(options)?.onToggle?.(open)
    }
    const toggle = () => set(!isOpen.value)
    const mark = () => {
      panel.value?.setAttribute('data-state', isOpen.value ? 'open' : 'closed')
      trigger.value?.setAttribute('aria-expanded', String(isOpen.value))
    }
    onMounted(() => {
      mark()
      controller.value = {
        repositions: 0,
        open: () => set(true),
        close: () => set(false),
        toggle,
        get isOpen() { return isOpen.value },
        reposition() { if (isOpen.value) this.repositions++ },
        destroy() {},
      }
      trigger.value?.addEventListener('click', toggle)
    })
    onBeforeUnmount(() => {
      trigger.value?.removeEventListener('click', toggle)
      set(false)
      controller.value = null
    })
    return { controller, isOpen }
  }
}

/** The panel, trigger, current options and controller of a call to a mocked usePopover (default: the latest). */
export function popoverCall(usePopover: Mock, index = -1) {
  const call = usePopover.mock.calls.at(index) as [Ref<HTMLElement | null>, Ref<HTMLElement | null>, MaybeRefOrGetter<PopoverOptions | undefined>]
  const result = usePopover.mock.results.at(index)!.value as { controller: Ref<FakePopoverController | null> }
  return {
    panel: call[0],
    trigger: call[1],
    options: (): PopoverOptions => toValue(call[2]) ?? {},
    controller: () => result.controller.value!,
  }
}
