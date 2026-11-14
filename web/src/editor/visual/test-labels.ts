import raw from '@/i18n/locales/writing-editor.en.json?raw'
import type { WritingViewLabels } from './tiptap-presentation'

/** English node view labels for tests that build the presentation extensions. */
export const testLabels = (JSON.parse(raw) as { view: WritingViewLabels }).view
