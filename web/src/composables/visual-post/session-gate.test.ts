import { expect, it, vi } from 'vitest'
import { SignedOutError } from '../../api/http-error'
import { createSourceSession } from '../../editor/visual/source-session'
import { useVisualPostDocument } from '../useVisualPostDocument'
import { createDocumentActions } from './actions'
import { createPostMediaOperations } from './media-operations'
import { createDocumentPreview } from './preview'
import { createTableRefresh } from './refresh'
import { createSessionGate } from './session-gate'
import { documentFixture, ids } from './test-fixtures'

it('refuses without sending while closed, and closes on a SignedOutError', async () => {
  const gate = createSessionGate(), request = vi.fn(async () => { throw new SignedOutError() })
  await expect(gate.run(request)).rejects.toBeInstanceOf(SignedOutError)
  expect(gate.signedOut.value).toBe(true)
  const next = vi.fn(async () => 'sent')
  await expect(gate.run(next)).rejects.toBeInstanceOf(SignedOutError)
  expect(next).not.toHaveBeenCalled()
  gate.signIn()
  await expect(gate.run(next)).resolves.toBe('sent')
})

/**
 * Never called: the type checker refuses each of these, because a builder of the post page's requests
 * without a gate would send them whoever is signed in.
 */
function builtWithoutGate() {
  const session = createSourceSession(documentFixture()), target = () => ({ kind: 'post' as const, postId: ids.post })
  // @ts-expect-error The gate is required.
  createPostMediaOperations({ space: 'blog', namePrefix: () => 'post' })
  // @ts-expect-error The gate is required.
  createTableRefresh({ session, space: 'blog', target, composing: () => false, selection: () => ({ anchor: 0, head: 0, affinity: 'after' }) })
  // @ts-expect-error The gate is required.
  createDocumentPreview({ session, space: 'blog', target })
  // @ts-expect-error The gate is required.
  void useVisualPostDocument({ userId: '7', editSession: 'session', space: 'blog', target: target() })
  // @ts-expect-error The gate is required.
  createDocumentActions(undefined as never, () => ({ category: 'journal' }), {})
}
void builtWithoutGate
