import { useI18n } from 'vue-i18n'
import postPageMessages from '@/i18n/locales/post-page.en.json'

/** Focused local messages still pass through the existing locale AST compiler. */
export function usePostPageI18n() {
  return useI18n<{ message: typeof postPageMessages }, 'en'>({ useScope: 'local', messages: { en: postPageMessages } })
}
