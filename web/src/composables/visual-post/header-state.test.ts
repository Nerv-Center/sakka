import { expect, it } from 'vitest'
import { saveState } from './header-state'
import type { OwnerFailure } from '../useVisualPostDocument'

type Input = Parameters<typeof saveState>[0]
it.each<[Input, ReturnType<typeof saveState>]>([
  [{ saved: false, dirty: false, conflict: false, busy: false, pending: false, failure: null }, 'not_saved'],
  [{ saved: true, dirty: false, conflict: false, busy: true, pending: false, failure: null }, 'saving'],
  [{ saved: true, dirty: false, conflict: false, busy: false, pending: false, failure: null }, 'saved'],
  [{ saved: true, dirty: false, conflict: true, busy: false, pending: false, failure: null }, 'not_saved'],
  [{ saved: true, dirty: true, conflict: false, busy: false, pending: true, failure: { code: 'unconfirmed' } }, 'failed'],
  [{ saved: true, dirty: true, conflict: false, busy: false, pending: false, failure: { code: 'signed_out' } }, 'signed_out'],
])('save state %#', (input, expected) => expect(saveState(input)).toBe(expected))

it.each<[OwnerFailure, ReturnType<typeof saveState>]>([
  [{ code: 'transport' }, 'failed'],
  [{ code: 'server', detail: 'Enter a title.' }, 'not_saved'],
  [{ code: 'conflict' }, 'not_saved'],
])('a %o failure on unsaved changes is %s', (failure, expected) =>
  expect(saveState({ saved: true, dirty: true, conflict: false, busy: false, pending: false, failure })).toBe(expected))

it('signed out wins over a running save', () =>
  expect(saveState({ saved: true, dirty: true, conflict: false, busy: true, pending: true, failure: { code: 'signed_out' } })).toBe('signed_out'))
