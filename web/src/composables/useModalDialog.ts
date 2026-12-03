import type { Ref } from 'vue'
import { useDialog, type UseDialogResult } from 'mood-web/vue'
import type { DialogOptions } from 'mood-web'

/** The options left to the caller; dismissal is always reported through `close`. */
export type ModalDialogOptions = Omit<DialogOptions, 'onRequestClose' | 'onClose'>

/**
 * mood-web's useDialog for a dialog that is open while it is mounted and that
 * the parent closes by unmounting it. Escape and a backdrop click (unless
 * `dismissible` or `closeOnBackdrop` is false) call `close`. mood-web reads
 * `options` each time it uses one, keeps the dialog open through the close
 * the browser forces on a second Escape, and does not report the close that
 * unmounting causes.
 */
export function useModalDialog(
  target: Ref<HTMLDialogElement | null>,
  close: () => void,
  options: () => ModalDialogOptions = () => ({}),
): UseDialogResult {
  return useDialog(target, () => ({ ...options(), onRequestClose: close }))
}
