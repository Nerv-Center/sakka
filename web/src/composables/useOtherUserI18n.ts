import { useI18n } from 'vue-i18n'
import otherUserMessages from '@/i18n/locales/other-user.en.json'

/** The texts of the window and the page head while another user is signed in. */
export function useOtherUserI18n() {
  return useI18n<{ message: typeof otherUserMessages }, 'en'>({ useScope: 'local', messages: { en: otherUserMessages } })
}
