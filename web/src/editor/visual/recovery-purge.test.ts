import { afterEach, expect, it, vi } from 'vitest'
import { PREVIEW_DATABASE, PREVIEW_STORE, purgeRecoveryStorage, RECOVERY_DATABASE, RECOVERY_PURGE_CHANNEL, RECOVERY_STORE } from './recovery-purge'
import { fileDraftSession } from './recovery'

/** An in-memory IndexedDB holding named databases of named stores, enough for opening, upgrading and clearing. */
function fakeIndexedDb(existing?: Map<string, Map<string, unknown>>, previews?: Map<string, unknown>) {
  const databases = new Map<string, { version: number; stores: Map<string, Map<string, unknown>> }>()
  if (existing) databases.set(RECOVERY_DATABASE, { version: 1, stores: existing })
  if (previews) databases.set(PREVIEW_DATABASE, { version: 1, stores: new Map([[PREVIEW_STORE, previews]]) })
  const opened: { name: string; version?: number; closed: boolean }[] = []
  const factory = {
    open(name: string, version?: number) {
      const request = {} as IDBOpenDBRequest & { result: IDBDatabase }
      const entry = { name, version, closed: false }
      opened.push(entry)
      setTimeout(() => {
        let database = databases.get(name)
        const upgrade = !database || (version ?? 1) > database.version
        database ??= { version: version ?? 1, stores: new Map() }
        databases.set(name, database)
        const stores = database.stores
        const db = {
          objectStoreNames: { contains: (store: string) => stores.has(store) },
          createObjectStore(store: string) { stores.set(store, new Map()) },
          close() { entry.closed = true },
          transaction(store: string) {
            const tx = { objectStore: () => ({ clear() { stores.get(store)!.clear(); setTimeout(() => tx.oncomplete?.()); return {} } }) } as unknown as IDBTransaction & { oncomplete?: () => void }
            if (!stores.has(store)) throw new DOMException('No such store', 'NotFoundError')
            return tx
          },
        } as unknown as IDBDatabase
        Object.defineProperty(request, 'result', { value: db })
        if (upgrade) { database.version = version ?? 1; request.onupgradeneeded?.({} as IDBVersionChangeEvent) }
        request.onsuccess?.({} as Event)
      })
      return request
    },
  } as unknown as IDBFactory
  return { factory, databases, opened }
}

afterEach(() => { localStorage.clear(); vi.unstubAllGlobals() })
function storedKeys() { return Array.from({ length: localStorage.length }, (_, index) => localStorage.key(index)!).sort() }

it('clears every stored copy and closes the databases', async () => {
  const documents = new Map<string, unknown>([['["7","blog","draft","a"]', { version: 1 }], ['["8","notes","post","b"]', { version: 1 }]])
  const previews = new Map<string, unknown>([['account:7:notes:post:b', { source: 'Unsaved text', html: '<p>Unsaved text</p>' }]])
  const { factory, opened } = fakeIndexedDb(new Map([[RECOVERY_STORE, documents]]), previews)
  await purgeRecoveryStorage(factory)
  expect(documents.size).toBe(0)
  expect(previews.size).toBe(0)
  expect(opened).toEqual([PREVIEW_DATABASE, RECOVERY_DATABASE].map(name => ({ name, version: 1, closed: true })))
})

it('tells the other tabs once every copy is gone', async () => {
  const documents = new Map<string, unknown>([['["7","blog","draft","a"]', { version: 1 }]])
  const { factory } = fakeIndexedDb(new Map([[RECOVERY_STORE, documents]]))
  const listener = new BroadcastChannel(RECOVERY_PURGE_CHANNEL)
  const heard = new Promise<number>(resolve => { listener.onmessage = () => resolve(documents.size) })
  try {
    await purgeRecoveryStorage(factory)
    expect(await heard).toBe(0)
  } finally { listener.close() }
})

it('creates the store when the database has none, so the purge succeeds on a fresh profile', async () => {
  const { factory, databases } = fakeIndexedDb()
  await purgeRecoveryStorage(factory)
  expect(databases.get(RECOVERY_DATABASE)?.stores.get(RECOVERY_STORE)?.size).toBe(0)
})

it('removes the salts that name file post copies, for every user, and leaves other keys', async () => {
  const location = { space: 'blog', category: 'journal', slug: 'a-story' }
  const first = (await fileDraftSession('7', location)).id
  await fileDraftSession('8', location)
  localStorage.setItem('sakka:theme', 'dark')
  expect(storedKeys().filter(key => key.startsWith('sakka:file-draft-salt:'))).toHaveLength(2)
  await purgeRecoveryStorage(fakeIndexedDb().factory)
  expect(storedKeys()).toEqual(['sakka:theme'])
  // The same post now gets a new session id, so no earlier copy can be found again.
  expect((await fileDraftSession('7', location)).id).not.toBe(first)
})

it('removes the unsaved text of notes and wiki pages, for every user', async () => {
  localStorage.setItem('sakka:draft:v2:7:notes/general/idea', '{"body":"Only in this browser"}')
  localStorage.setItem('sakka:draft:v2:8:new:wiki/guides', '{"body":"Of another user"}')
  localStorage.setItem('sakka:draft:new', '{"body":"From an older version"}')
  localStorage.setItem('sakka:theme', 'dark')
  await purgeRecoveryStorage(fakeIndexedDb().factory)
  expect(storedKeys()).toEqual(['sakka:theme'])
})

it('resolves when the browser has no IndexedDB, still removing the salts', async () => {
  await fileDraftSession('7', { space: 'blog', category: 'journal', slug: 'a-story' })
  vi.stubGlobal('indexedDB', undefined)
  await expect(purgeRecoveryStorage()).resolves.toBeUndefined()
  expect(storedKeys()).toEqual([])
})
