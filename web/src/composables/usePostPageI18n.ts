import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import postPageMessages from '@/i18n/locales/post-page.en.json'
import { useLocale } from './useLocale'

/** Focused local messages still pass through the existing locale AST compiler. */
export function usePostPageI18n() {
  const i18n = useI18n<{ message: typeof postPageMessages }, 'en'>({ useScope: 'local', messages: { en: postPageMessages } })
  const site = useLocale().locale
  /** The one locale for every date and time on the post page: the site's configured locale, else the page language. */
  const dateLocale = computed(() => site.value || i18n.locale.value)
  return { ...i18n, dateLocale }
}
