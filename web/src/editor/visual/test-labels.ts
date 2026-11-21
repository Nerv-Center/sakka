import { MediaUploadError, type EditorMediaOperations } from './editor-host'
import { createI18n } from 'vue-i18n'
import messages from '@/i18n/locales/writing-editor.en.json'
import { writingViewLabels, type Translate } from '../../composables/writing-view-labels'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: messages as never } }) as unknown as { global: { t: Translate } }

/** English node view labels for tests that build the presentation extensions. */
export const testLabels = writingViewLabels(i18n.global.t, () => 'en')

/** A media library with nothing in it, for tests that mount the writing view without media. */
export const testMedia: EditorMediaOperations = { list: async () => [], resolve: async () => undefined, upload: async () => { throw new MediaUploadError('server') } }
