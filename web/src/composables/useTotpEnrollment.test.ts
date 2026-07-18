import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

const startTotpSetup = vi.fn()
const confirmTotpSetup = vi.fn()
vi.mock('@/api/client', () => ({
  startTotpSetup: (...args: unknown[]) => startTotpSetup(...args),
  confirmTotpSetup: (...args: unknown[]) => confirmTotpSetup(...args),
}))

import { useTotpEnrollment } from './useTotpEnrollment'

function make(onEnrolled = vi.fn()) {
  return {
    onEnrolled,
    enrollment: useTotpEnrollment({
      onEnrolled,
      startFailedMessage: 'Failed to start setup',
      invalidCodeMessage: 'Invalid code',
    }),
  }
}

describe('useTotpEnrollment', () => {
  beforeEach(() => {
    startTotpSetup.mockReset().mockResolvedValue({ secret: 'ABC123', otpauth_uri: 'otpauth://totp/x' })
    confirmTotpSetup.mockReset().mockResolvedValue(undefined)
  })

  it('starts idle with no secret', () => {
    const { enrollment } = make()
    expect(enrollment.step.value).toBe('idle')
    expect(enrollment.secret.value).toBe('')
    expect(enrollment.starting.value).toBe(false)
    expect(enrollment.confirming.value).toBe(false)
  })

  it('start() fetches the secret+uri and advances to the confirm step', async () => {
    const { enrollment } = make()
    const p = enrollment.start()
    expect(enrollment.starting.value).toBe(true)
    await p

    expect(enrollment.step.value).toBe('confirm')
    expect(enrollment.secret.value).toBe('ABC123')
    expect(enrollment.uri.value).toBe('otpauth://totp/x')
    expect(enrollment.starting.value).toBe(false)
    expect(enrollment.error.value).toBe('')
  })

  it('start() failure surfaces the error and stays idle', async () => {
    startTotpSetup.mockRejectedValue(new Error('boom'))
    const { enrollment } = make()
    await enrollment.start()
    expect(enrollment.error.value).toBe('boom')
    expect(enrollment.step.value).toBe('idle')
    expect(enrollment.starting.value).toBe(false)
  })

  it('confirm() trims the code, calls onEnrolled, then resets back to idle', async () => {
    const { enrollment, onEnrolled } = make()
    await enrollment.start()
    enrollment.code.value = ' 123456 '

    const p = enrollment.confirm()
    expect(enrollment.confirming.value).toBe(true)
    await p

    expect(confirmTotpSetup).toHaveBeenCalledWith('123456')
    expect(onEnrolled).toHaveBeenCalledTimes(1)
    expect(enrollment.step.value).toBe('idle')
    expect(enrollment.code.value).toBe('')
    expect(enrollment.secret.value).toBe('')
    expect(enrollment.confirming.value).toBe(false)
  })

  it('confirm() failure surfaces the error, does not call onEnrolled, and stays on the confirm step with the secret intact', async () => {
    confirmTotpSetup.mockRejectedValue(new Error('bad code'))
    const { enrollment, onEnrolled } = make()
    await enrollment.start()
    enrollment.code.value = '000000'

    await enrollment.confirm()

    expect(enrollment.error.value).toBe('bad code')
    expect(onEnrolled).not.toHaveBeenCalled()
    expect(enrollment.step.value).toBe('confirm')
    expect(enrollment.secret.value).toBe('ABC123')
    expect(enrollment.confirming.value).toBe(false)
  })

  it('reset() clears back to idle (the Cancel/Start-over action)', async () => {
    const { enrollment } = make()
    await enrollment.start()
    enrollment.code.value = '123456'

    enrollment.reset()

    expect(enrollment.step.value).toBe('idle')
    expect(enrollment.code.value).toBe('')
    expect(enrollment.secret.value).toBe('')
  })

  describe('copySecret()', () => {
    afterEach(() => vi.unstubAllGlobals())

    it('writes the current secret to the clipboard', async () => {
      const writeText = vi.fn().mockResolvedValue(undefined)
      vi.stubGlobal('navigator', { clipboard: { writeText } })
      const { enrollment } = make()
      await enrollment.start()

      enrollment.copySecret()

      expect(writeText).toHaveBeenCalledWith('ABC123')
    })

    it('a rejected clipboard write does not throw', async () => {
      const writeText = vi.fn().mockRejectedValue(new Error('denied'))
      vi.stubGlobal('navigator', { clipboard: { writeText } })
      const { enrollment } = make()
      await enrollment.start()

      expect(() => enrollment.copySecret()).not.toThrow()
    })
  })
})
