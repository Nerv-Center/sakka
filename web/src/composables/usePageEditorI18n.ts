import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/page-editor.en.json'

/** Focused local messages still pass through the existing locale AST compiler. */
export function usePageEditorI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
