/**
 * The browser may still be reading the blob when `click()` returns, so its object URL is revoked this long after the
 * click rather than at once.
 */
export const REVOKE_AFTER_MS = 1000

/** Saves `blob` as a file named `fileName` through a temporary link, and revokes the link's object URL afterwards. */
export function downloadBlob(blob: Blob, fileName: string): void {
  const url = URL.createObjectURL(blob), anchor = document.createElement('a')
  anchor.href = url
  anchor.download = fileName
  document.body.appendChild(anchor)
  try {
    anchor.click()
  } finally {
    anchor.remove()
    setTimeout(() => URL.revokeObjectURL(url), REVOKE_AFTER_MS)
  }
}
