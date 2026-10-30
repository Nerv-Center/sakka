import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/investigations.en.json'

export function useInvestigationI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
