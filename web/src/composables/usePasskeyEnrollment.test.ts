import { describe, it, expect, vi, beforeEach } from 'vitest'

const startPasskeyRegistration = vi.fn()
const finishPasskeyRegistration = vi.fn()
vi.mock('@/api/client', () => ({
  startPasskeyRegistration: (...args: unknown[]) => startPasskeyRegistration(...args),
  finishPasskeyRegistration: (...args: unknown[]) => finishPasskeyRegistration(...args),
}))

const startRegistration = vi.fn()
vi.mock('@simplewebauthn/browser', () => ({
  startRegistration: (...args: unknown[]) => startRegistration(...args),
}))

import { usePasskeyEnrollment } from './usePasskeyEnrollment'
import type { PasskeyInfo } from '@/api/types'

const FAKE_INFO: PasskeyInfo = { id: 1, user_id: 1, name: 'MacBook', created_at: 1700000000, last_used_at: null }

function make(onEnrolled = vi.fn()) {
  return { onEnrolled, enrollment: usePasskeyEnrollment({ onEnrolled, registrationFailedMessage: 'Registration failed' }) }
}

describe('usePasskeyEnrollment', () => {
  beforeEach(() => {
    startPasskeyRegistration.mockReset().mockResolvedValue({ state_id: 's1', options: { publicKey: {} } })
    finishPasskeyRegistration.mockReset().mockResolvedValue(FAKE_INFO)
    startRegistration.mockReset().mockResolvedValue({ id: 'cred1' })
  })

  it('starts idle: not adding, no error', () => {
    const { enrollment } = make()
    expect(enrollment.adding.value).toBe(false)
    expect(enrollment.error.value).toBe('')
  })

  it('an empty/whitespace-only name is a no-op — no API calls, no callback', async () => {
    const { enrollment, onEnrolled } = make()
    await enrollment.addPasskey('   ')
    expect(startPasskeyRegistration).not.toHaveBeenCalled()
    expect(onEnrolled).not.toHaveBeenCalled()
    expect(enrollment.adding.value).toBe(false)
  })

  it('happy path: runs the ceremony with the trimmed name and calls onEnrolled with the resulting PasskeyInfo', async () => {
    const { enrollment, onEnrolled } = make()

    const p = enrollment.addPasskey('  MacBook  ')
    expect(enrollment.adding.value).toBe(true)
    await p

    expect(startPasskeyRegistration).toHaveBeenCalledTimes(1)
    expect(startRegistration).toHaveBeenCalledWith({ optionsJSON: {} })
    expect(finishPasskeyRegistration).toHaveBeenCalledWith('s1', 'MacBook', { id: 'cred1' })
    expect(onEnrolled).toHaveBeenCalledWith(FAKE_INFO)
    expect(enrollment.adding.value).toBe(false)
    expect(enrollment.error.value).toBe('')
  })

  it('a failure with its own message surfaces that message verbatim', async () => {
    startPasskeyRegistration.mockRejectedValue(new Error('network down'))
    const { enrollment, onEnrolled } = make()
    await enrollment.addPasskey('Key')
    expect(enrollment.error.value).toBe('network down')
    expect(onEnrolled).not.toHaveBeenCalled()
    expect(enrollment.adding.value).toBe(false)
  })

  it('a non-Error, non-string rejection falls back to the given registrationFailedMessage', async () => {
    startPasskeyRegistration.mockRejectedValue({ weird: 'shape' })
    const { enrollment } = make()
    await enrollment.addPasskey('Key')
    expect(enrollment.error.value).toBe('Registration failed')
  })

  it('a user-cancelled ceremony (message containing "cancel") is swallowed, not surfaced', async () => {
    startRegistration.mockRejectedValue(new Error('The operation either timed out or was not allowed, cancelled'))
    const { enrollment, onEnrolled } = make()
    await enrollment.addPasskey('Key')
    expect(enrollment.error.value).toBe('')
    expect(onEnrolled).not.toHaveBeenCalled()
  })

  it('an aborted ceremony (message containing "abort") is swallowed too', async () => {
    startRegistration.mockRejectedValue(new Error('AbortError: signal was aborted'))
    const { enrollment } = make()
    await enrollment.addPasskey('Key')
    expect(enrollment.error.value).toBe('')
  })
})
