import { onBeforeUnmount, type Ref } from 'vue'
import { useDialog, type UseDialogResult } from 'mood-web/vue'
import type { DialogOptions } from 'mood-web'

/** The options left to the caller; dismissal is always reported through `close`. */
export type ModalDialogOptions = Omit<DialogOptions, 'dismissible' | 'onRequestClose' | 'onClose'>

/**
 * mood-web's useDialog for a dialog that is open while it is mounted and that
 * the parent closes by unmounting it. Escape, a backdrop click (unless
 * `closeOnBackdrop` is false) and a close the browser makes on its own (a
 * second Escape with no user activation in between) all call `close`, so the
 * parent's state follows the dialog. The close that unmounting causes is not
 * reported.
 */
export function useModalDialog(
  target: Ref<HTMLDialogElement | null>,
  close: () => void,
  options: () => ModalDialogOptions = () => ({}),
): UseDialogResult {
  // Registered before useDialog, so it is set when mood-web reports that close.
  let unmounting = false
  onBeforeUnmount(() => { unmounting = true })
  return useDialog(target, () => ({
    ...options(),
    dismissible: true,
    onRequestClose: close,
    onClose: () => { if (!unmounting) close() },
  }))
}
