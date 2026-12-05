import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/users.en.json'

/** Strings of the Users table; call once per component, since vue-i18n warns on a second local-scope call. */
export function useUsersI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
