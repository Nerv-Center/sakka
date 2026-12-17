import { useI18n } from 'vue-i18n'
import messages from '@/i18n/locales/media-file-details.en.json'

/** Strings of the media file details and the focal point picker; call once per component, since vue-i18n warns on a second local-scope call. */
export function useMediaFileDetailsI18n() {
  return useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
}
