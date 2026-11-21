/**
 * Removes the browser copies of unsaved post text, for sign-out: every record in the recovery store, and the
 * salts that file post copies are found by. It imports nothing, so the sign-out path loads no editor code.
 * Once the store is cleared it says so on `RECOVERY_PURGE_CHANNEL`, so a post page open in another tab can write
 * the copy of its unsaved text again. A post opened from a file puts its salt back when it writes that copy
 * (`restoreFileDraftSalt`).
 */
export const RECOVERY_DATABASE = 'sakka-document-recovery'
export const RECOVERY_STORE = 'documents'
/** The BroadcastChannel name a purge announces itself on. */
export const RECOVERY_PURGE_CHANNEL = 'sakka-document-recovery-purge'
/** Prefix of the localStorage keys holding each user's file draft salt (`fileDraftSession`); the user id follows it. */
export const FILE_DRAFT_SALT_PREFIX = 'sakka:file-draft-salt:'

/**
 * Clears the recovery store and the file draft salts of every user. Resolves when the browser has no
 * IndexedDB. A failure to remove the salts is thrown after the store has been cleared.
 */
export async function purgeRecoveryStorage(factory: IDBFactory | undefined = globalThis.indexedDB): Promise<void> {
  let saltFailure: unknown
  try { removeSalts() } catch (error) { saltFailure = error }
  if (factory) await clearStore(factory)
  announcePurge()
  if (saltFailure !== undefined) throw saltFailure
}

function announcePurge() {
  if (typeof BroadcastChannel === 'undefined') return
  const channel = new BroadcastChannel(RECOVERY_PURGE_CHANNEL)
  try { channel.postMessage('purged') } finally { channel.close() }
}

function removeSalts() {
  const storage = globalThis.localStorage
  if (!storage) return
  const keys: string[] = []
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index)
    if (key?.startsWith(FILE_DRAFT_SALT_PREFIX)) keys.push(key)
  }
  for (const key of keys) storage.removeItem(key)
}

async function clearStore(factory: IDBFactory) {
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    const request = factory.open(RECOVERY_DATABASE, 1)
    request.onupgradeneeded = () => { if (!request.result.objectStoreNames.contains(RECOVERY_STORE)) request.result.createObjectStore(RECOVERY_STORE) }
    request.onerror = () => reject(request.error ?? new Error('Recovery storage could not be opened'))
    request.onsuccess = () => resolve(request.result)
  })
  try {
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(RECOVERY_STORE, 'readwrite')
      tx.oncomplete = () => resolve()
      tx.onabort = () => reject(tx.error ?? new Error('Recovery storage was not cleared'))
      tx.objectStore(RECOVERY_STORE).clear()
    })
  } finally { db.close() }
}
