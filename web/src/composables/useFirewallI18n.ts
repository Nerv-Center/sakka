import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/firewall.en.json'

/** Setup-state strings of the Firewall Automated tab; call once per component, since vue-i18n warns on a second local-scope call. */
export function useFirewallI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
