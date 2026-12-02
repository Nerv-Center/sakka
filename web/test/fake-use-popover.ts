import { onBeforeUnmount, onMounted, ref, shallowRef, toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import type { Mock } from 'vitest'
import type { PopoverController, PopoverOpenOptions, PopoverOptions } from 'mood-web'

/** The fake controller, with a count of reposition() calls and the source of the current open. */
export interface FakePopoverController extends PopoverController {
  repositions: number
  readonly source: HTMLElement | null
}

/**
 * A stand-in for mood-web's usePopover in happy-dom unit tests, which have no
 * popover API. As in the library:
 * - `isOpen` and `beforetoggle` on the panel change in the same task as
 *   open() and close(); `aria-expanded` on the trigger or this open's source
 *   too.
 * - onToggle, the `isOpen` ref and `data-state` on the panel follow one task
 *   later (a microtask here, the native `toggle` event there), and an open
 *   and close in between report no change.
 * - toggle({ source }) from another source moves the panel there.
 * - A click on the trigger toggles it, as the browser does for a popover's
 *   invoker. Unmounting an open popover reports the close.
 */
export function fakeUsePopover() {
  return (panel: Ref<HTMLElement | null>, trigger: Ref<HTMLElement | null>, options: MaybeRefOrGetter<PopoverOptions | undefined> = {}) => {
    const controller = shallowRef<FakePopoverController | null>(null)
    const isOpen = ref(false)
    let shown = false
    let source: HTMLElement | null = null
    let pending = false

    const report = () => {
      pending = false
      if (isOpen.value === shown) return
      isOpen.value = shown
      panel.value?.setAttribute('data-state', shown ? 'open' : 'closed')
      toValue(options)?.onToggle?.(shown)
    }
    const set = (open: boolean, from: HTMLElement | null = null) => {
      if (shown === open) return
      panel.value?.dispatchEvent(Object.assign(new Event('beforetoggle'), { oldState: open ? 'closed' : 'open', newState: open ? 'open' : 'closed' }))
      shown = open
      if (open) source = from
      ;(source ?? trigger.value)?.setAttribute('aria-expanded', String(open))
      if (!open) source = null
      if (!pending) { pending = true; queueMicrotask(report) }
    }
    const toggle = (opts: PopoverOpenOptions = {}) => {
      const from = opts.source ?? null
      if (!shown) { set(true, from); return }
      const moves = from !== null && from !== source
      set(false)
      if (moves) set(true, from)
    }
    const onTriggerClick = () => toggle()

    onMounted(() => {
      panel.value?.setAttribute('data-state', 'closed')
      trigger.value?.setAttribute('aria-expanded', 'false')
      controller.value = {
        repositions: 0,
        get source() { return source },
        open: (opts: PopoverOpenOptions = {}) => set(true, opts.source ?? null),
        close: () => set(false),
        toggle,
        get isOpen() { return shown },
        reposition() { if (shown) this.repositions++ },
        destroy() {},
      }
      trigger.value?.addEventListener('click', onTriggerClick)
    })
    onBeforeUnmount(() => {
      trigger.value?.removeEventListener('click', onTriggerClick)
      set(false)
      report()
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
