/**
 * Whether a modal <dialog> is open in `doc`. The page behind a modal dialog
 * is inert, so page-level shortcuts check this and leave their keys to the
 * dialog: while one is open, focus is inside it or, after Tab leaves for the
 * browser chrome, on the body, so the event target alone cannot tell.
 */
export function isModalDialogOpen(doc: Document = document): boolean {
  for (const dialog of doc.querySelectorAll('dialog[open]')) {
    if (dialog.matches(':modal')) return true
  }
  return false
}
