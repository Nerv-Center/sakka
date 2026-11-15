import messages from '@/i18n/locales/writing-editor.en.json'
import type { WritingViewLabels } from '../editor/visual/tiptap-presentation'

/** The part of a Vue I18n composer the labels need. */
export type Translate = (key: string, named?: Record<string, unknown> | number) => string

/** Translated labels for the node views, including the phrases that take a count or a name. */
export function writingViewLabels(t: Translate): WritingViewLabels {
  const strings = Object.fromEntries(Object.keys(messages.view).map(key => [key, t(`view.${key}`)]))
  const rowCount = (rows: number) => t('table.rowCount', rows)
  return { ...strings as Omit<WritingViewLabels, 'rowCount' | 'tableSize' | 'imageNotFound' | 'videoNotFound' | 'couldNotLoadImage' | 'couldNotLoadVideo' | 'youtubeVideo'>, rowCount,
    tableSize: (rows, columns) => t('table.size', { rows: rowCount(rows), columns: t('table.columnCount', columns) }),
    imageNotFound: name => t('media.imageNotFound', { name }), videoNotFound: name => t('media.videoNotFound', { name }),
    couldNotLoadImage: name => t('media.couldNotLoadImage', { name }), couldNotLoadVideo: name => t('media.couldNotLoadVideo', { name }),
    youtubeVideo: title => t('media.youtubeVideo', { title }) }
}
