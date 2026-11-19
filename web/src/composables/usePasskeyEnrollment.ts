import { ref } from 'vue'
import { startRegistration, type PublicKeyCredentialCreationOptionsJSON } from '@simplewebauthn/browser'
import { startPasskeyRegistration, finishPasskeyRegistration } from '@/api/client'
import { extractPublicKey } from '@/utils/webauthn'
import { toErrorMessage } from '@/utils/error'
import type { PasskeyInfo } from '@/api/types'

/**
 * The passkey registration flow shared by ProfileSection (adds the new key to
 * the user's own list) and MfaSetupPage (first-run enrollment, which
 * navigates away on success) — both drove the identical start/finish
 * WebAuthn ceremony independently before this extraction. `onEnrolled` is
 * how the two callers diverge; everything up to that point is verbatim.
 */
export function usePasskeyEnrollment(options: {
  onEnrolled: (info: PasskeyInfo) => void
  /** Translated fallback shown when the failure carries no message of its own. */
  registrationFailedMessage: string
}) {
  const adding = ref(false)
  const error = ref('')

  async function addPasskey(name: string) {
    const trimmed = name.trim()
    if (!trimmed) return
    error.value = ''
    adding.value = true
    try {
      const { state_id, options: regOptions } = await startPasskeyRegistration()
      const credential = await startRegistration({
        optionsJSON: extractPublicKey(regOptions) as unknown as PublicKeyCredentialCreationOptionsJSON,
      })
      const info = await finishPasskeyRegistration(state_id, trimmed, credential)
      options.onEnrolled(info)
    } catch (e: unknown) {
      const msg = toErrorMessage(e, options.registrationFailedMessage)
      // The user dismissing the browser's own passkey prompt isn't a real
      // error — don't surface a banner for a cancel/abort.
      if (!msg.toLowerCase().includes('cancel') && !msg.toLowerCase().includes('abort')) {
        error.value = msg || options.registrationFailedMessage
      }
    } finally {
      adding.value = false
    }
  }

  return { adding, error, addPasskey }
}
