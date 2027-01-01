/**
 * Removes the browser copies of unsaved text, for sign-out: every record in the recovery store, the salts that
 * file post copies are found by, the copies of the editor for notes and wiki pages, and its previews, which hold the
 * text they were made from. It imports nothing, so the sign-out path loads no editor code.
 * Once the store is cleared it says so on `RECOVERY_PURGE_CHANNEL`, so a post page open in another tab can write
 * the copy of its unsaved text again. A post opened from a file puts its salt back when it writes that copy
 * (`restoreFileDraftSalt`). A note open in another tab writes its copy again when that tab is left.
 */
export const RECOVERY_DATABASE = 'sakka-document-recovery'
export const RECOVERY_STORE = 'documents'
/** The editor's last previews (`useEditorPreview`). */
export const PREVIEW_DATABASE = 'sakka-preview-cache'
export const PREVIEW_STORE = 'previews'
/** The BroadcastChannel name a purge announces itself on. */
export const RECOVERY_PURGE_CHANNEL = 'sakka-document-recovery-purge'
/** Prefix of the localStorage keys holding each user's file draft salt (`fileDraftSession`); the user id follows it. */
export const FILE_DRAFT_SALT_PREFIX = 'sakka:file-draft-salt:'
/** Prefix of the localStorage keys holding the unsaved text of notes and wiki pages (`useDraftAutosave`). */
export const TEXT_COPY_PREFIX = 'sakka:draft:'

/**
 * Clears both stores and every user's localStorage copies. Resolves when the browser has no IndexedDB. A failure to
 * clear localStorage or the previews is thrown after the recovery store has been cleared.
 */
export async function purgeRecoveryStorage(factory: IDBFactory | undefined = globalThis.indexedDB): Promise<void> {
  let failure: unknown
  try { removeStoredKeys() } catch (error) { failure = error }
  if (factory) {
    try { await clearStore(factory, PREVIEW_DATABASE, PREVIEW_STORE) } catch (error) { failure ??= error }
    await clearStore(factory, RECOVERY_DATABASE, RECOVERY_STORE)
  }
  announcePurge()
  if (failure !== undefined) throw failure
}

function announcePurge() {
  if (typeof BroadcastChannel === 'undefined') return
  const channel = new BroadcastChannel(RECOVERY_PURGE_CHANNEL)
  try { channel.postMessage('purged') } finally { channel.close() }
}

function removeStoredKeys() {
  const storage = globalThis.localStorage
  if (!storage) return
  const keys: string[] = []
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index)
    if (key?.startsWith(FILE_DRAFT_SALT_PREFIX) || key?.startsWith(TEXT_COPY_PREFIX)) keys.push(key)
  }
  for (const key of keys) storage.removeItem(key)
}

async function clearStore(factory: IDBFactory, database: string, store: string) {
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    const request = factory.open(database, 1)
    request.onupgradeneeded = () => { if (!request.result.objectStoreNames.contains(store)) request.result.createObjectStore(store) }
    request.onerror = () => reject(request.error ?? new Error(`${database} could not be opened`))
    request.onsuccess = () => resolve(request.result)
  })
  try {
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(store, 'readwrite')
      tx.oncomplete = () => resolve()
      tx.onabort = () => reject(tx.error ?? new Error(`${database} was not cleared`))
      tx.objectStore(store).clear()
    })
  } finally { db.close() }
}
