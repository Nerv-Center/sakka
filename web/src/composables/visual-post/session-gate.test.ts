import { expect, it, vi } from 'vitest'
import { SignedOutError, UserChangedError } from '../../api/http-error'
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

it('remembers whether the session ended or another user signed in, and refuses with the matching error', async () => {
  const gate = createSessionGate(), next = vi.fn(async () => 'sent')
  expect(gate.reason.value).toBeNull()
  await expect(gate.run(async () => { throw new UserChangedError() })).rejects.toBeInstanceOf(UserChangedError)
  expect([gate.signedOut.value, gate.reason.value]).toEqual([true, 'user_changed'])
  await expect(gate.run(next)).rejects.toBeInstanceOf(UserChangedError)
  expect(next).not.toHaveBeenCalled()
  gate.signIn()
  await expect(gate.run(async () => { throw new SignedOutError() })).rejects.toBeInstanceOf(SignedOutError)
  expect(gate.reason.value).toBe('signed_out')
  const refused = await gate.run(next).catch((error: unknown) => error)
  expect(refused).toBeInstanceOf(SignedOutError)
  expect(refused).not.toBeInstanceOf(UserChangedError)
  gate.signOut('user_changed')
  expect(gate.reason.value).toBe('user_changed')
  gate.signIn()
  expect([gate.signedOut.value, gate.reason.value]).toEqual([false, null])
  gate.signOut()
  expect(gate.reason.value).toBe('signed_out')
})

it('takes the reason from the latest answer when a request sent earlier answers after the gate closed', async () => {
  const gate = createSessionGate()
  let answerLate!: (error: unknown) => void
  const late = gate.run(() => new Promise((_resolve, reject) => { answerLate = reject }))
  await expect(gate.run(async () => { throw new UserChangedError() })).rejects.toBeInstanceOf(UserChangedError)
  answerLate(new SignedOutError())
  await expect(late).rejects.toBeInstanceOf(SignedOutError)
  expect(gate.reason.value).toBe('signed_out')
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
