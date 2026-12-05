import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/invitations.en.json'

/** Call once per component: vue-i18n warns on a second local-scope call, so composables take the `t` it returns. */
export function useInvitationsI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}

export type InvitationsTranslate = ReturnType<typeof useInvitationsI18n>['t']
