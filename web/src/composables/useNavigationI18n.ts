import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/navigation.en.json'

export function useNavigationI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
