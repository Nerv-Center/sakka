import { ref } from 'vue'
import { startTotpSetup, confirmTotpSetup } from '@/api/client'
import { toErrorMessage } from '@/utils/error'

/**
 * The TOTP enrollment flow shared by ProfileSection and MfaSetupPage: request a
 * secret (+ otpauth URI), show it for the user to add to their
 * authenticator app, then confirm with a 6-digit code. `onEnrolled` is how
 * the two callers diverge — Profile flips its local `totpEnabled` flag, Mfa
 * navigates away — everything up to that point is verbatim.
 */
export function useTotpEnrollment(options: {
  onEnrolled: () => void
  startFailedMessage: string
  invalidCodeMessage: string
}) {
  const step = ref<'idle' | 'confirm'>('idle')
  const secret = ref('')
  const uri = ref('')
  const code = ref('')
  const starting = ref(false)
  const confirming = ref(false)
  const error = ref('')

  /** Back to idle with no secret/code lingering — the Cancel/Start-over action. */
  function reset() {
    step.value = 'idle'
    code.value = ''
    secret.value = ''
  }

  async function start() {
    error.value = ''
    starting.value = true
    try {
      const { secret: s, otpauth_uri } = await startTotpSetup()
      secret.value = s
      uri.value = otpauth_uri
      step.value = 'confirm'
    } catch (e: unknown) {
      error.value = toErrorMessage(e, options.startFailedMessage)
    } finally {
      starting.value = false
    }
  }

  async function confirm() {
    error.value = ''
    confirming.value = true
    try {
      await confirmTotpSetup(code.value.trim())
      options.onEnrolled()
      reset()
    } catch (e: unknown) {
      error.value = toErrorMessage(e, options.invalidCodeMessage)
    } finally {
      confirming.value = false
    }
  }

  function copySecret() {
    navigator.clipboard.writeText(secret.value).catch(() => {})
  }

  return { step, secret, uri, code, starting, confirming, error, start, confirm, copySecret, reset }
}
