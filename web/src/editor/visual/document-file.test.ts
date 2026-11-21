/** documentFile asks a syntax worker started for the one request, and terminates it whatever the answer. */
import { expect, it, vi } from 'vitest'
import { documentFile } from './document-file'
import type { DocumentDraft } from './document-types'
import type { DocumentFileMessage, DocumentFileReply } from './types'

const draft: DocumentDraft = { frontmatter: { raw: '---\ntitle = "Notes"\n---', bodySeparator: '\n' }, body: 'Text', tableSources: [],
  metadata: { title: 'Notes', tags: [], summary: '', byline: '', draft: false, date: '2026-11-01', publishAt: null, visibility: 'public', sticky: false,
    parentCategory: null, parentSlug: null, license: null, cover: null } }

/**
 * A worker that gives `answer` for the request it is sent, throws on start, never answers, or whose script does not
 * load (browsers then fire a plain error Event with no message).
 */
function fakeWorker(answer: ((message: DocumentFileMessage) => Omit<DocumentFileReply, 'id'>) | 'fails' | 'silent' | 'unloadable') {
  const worker = {
    sent: [] as DocumentFileMessage[],
    onmessage: null as ((event: MessageEvent<DocumentFileReply>) => void) | null,
    onerror: null as ((event: ErrorEvent) => void) | null,
    terminate: vi.fn(),
    postMessage(message: DocumentFileMessage) {
      this.sent.push(message)
      void Promise.resolve().then(() => {
        if (answer === 'silent') return
        if (answer === 'unloadable') this.onerror?.(new Event('error') as ErrorEvent)
        else if (answer === 'fails') this.onerror?.({ message: 'Failed to load the worker script' } as ErrorEvent)
        else this.onmessage?.({ data: { id: message.id, ...answer(message) } } as MessageEvent<DocumentFileReply>)
      })
    },
  }
  return worker
}

it('sends the draft as JSON and resolves with the file', async () => {
  const worker = fakeWorker(() => ({ file: '---\ntitle = "Notes"\n---\nText' }))
  await expect(documentFile(draft, () => worker as unknown as Worker)).resolves.toBe('---\ntitle = "Notes"\n---\nText')
  expect(worker.sent).toEqual([{ id: 1, request: { kind: 'documentFile', draftJson: JSON.stringify(draft) } }])
  expect(worker.terminate).toHaveBeenCalledTimes(1)
})

it('rejects with the reason the draft was refused, and terminates the worker', async () => {
  const worker = fakeWorker(() => ({ error: 'Invalid post frontmatter' }))
  await expect(documentFile(draft, () => worker as unknown as Worker)).rejects.toThrow('Invalid post frontmatter')
  expect(worker.terminate).toHaveBeenCalledTimes(1)
})

it('rejects when the worker does not start, and terminates it', async () => {
  const worker = fakeWorker('fails')
  await expect(documentFile(draft, () => worker as unknown as Worker)).rejects.toThrow('Failed to load the worker script')
  expect(worker.terminate).toHaveBeenCalledTimes(1)
})

it('names the worker script and the event when the script does not load', async () => {
  const worker = fakeWorker('unloadable')
  await expect(documentFile(draft, () => worker as unknown as Worker)).rejects.toThrow(/^The post file worker did not start: error event for \S*syntax-worker/)
  expect(worker.terminate).toHaveBeenCalledTimes(1)
})

it('gives up after 15 seconds without an answer, and terminates the worker', async () => {
  vi.useFakeTimers()
  try {
    const worker = fakeWorker('silent')
    const file = documentFile(draft, () => worker as unknown as Worker)
    const settled = vi.fn()
    file.then(settled, settled)
    await vi.advanceTimersByTimeAsync(14_999)
    expect(settled).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    await expect(file).rejects.toThrow('No answer from the post file worker within 15 seconds')
    expect(worker.terminate).toHaveBeenCalledTimes(1)
  } finally {
    vi.useRealTimers()
  }
})
