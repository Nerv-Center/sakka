import { onBeforeUnmount, onMounted, shallowRef, toValue, type MaybeRefOrGetter, type Ref } from 'vue'
import type { Mock } from 'vitest'
import type { DialogController, DialogOptions } from 'mood-web'

/**
 * A stand-in for mood-web's useDialog in happy-dom unit tests: its controller
 * calls `open` on open(), and, like the real destroy(), it reports a close
 * through onClose when the component unmounts.
 */
export function fakeUseDialog(open: () => void) {
  return (_target: unknown, options: MaybeRefOrGetter<DialogOptions | undefined>) => {
    const controller = shallowRef<DialogController | null>(null)
    onMounted(() => {
      controller.value = { open, close() {}, isOpen: true, busy() {}, isBusy: false, destroy() {} }
    })
    onBeforeUnmount(() => {
      toValue(options)?.onClose?.('api')
      controller.value = null
    })
    return { controller }
  }
}

/** The element and the current options of the latest call to a mocked useDialog. */
export function dialogCall(useDialog: Mock) {
  const call = useDialog.mock.calls.at(-1) as [Ref<HTMLDialogElement | null>, MaybeRefOrGetter<DialogOptions | undefined>]
  return { target: call[0], options: (): DialogOptions => toValue(call[1]) ?? {} }
}
