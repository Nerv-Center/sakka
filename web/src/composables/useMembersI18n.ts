import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/members.en.json'

/** Strings of a space's Members list; call once per component, since vue-i18n warns on a second local-scope call. */
export function useMembersI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
