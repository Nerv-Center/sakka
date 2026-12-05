import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/addons.en.json'

/** Strings of the Addons page; call once per component, since vue-i18n warns on a second local-scope call. */
export function useAddonsI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
