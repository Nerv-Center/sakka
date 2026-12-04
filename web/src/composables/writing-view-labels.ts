import messages from '@/i18n/locales/writing-editor.en.json'
import { formatDateTime } from '../utils/time-format'
import type { WritingViewLabels } from '../editor/visual/tiptap-presentation'

/** The part of a Vue I18n composer the labels need. */
export type Translate = (key: string, named?: Record<string, unknown> | number) => string

/** Translated labels for the node views, including the phrases that take a count or a name, and percentages in `locale()`. */
export function writingViewLabels(t: Translate, locale: () => string): WritingViewLabels {
  const strings = Object.fromEntries(Object.keys(messages.view).map(key => [key, t(`view.${key}`)]))
  const rowCount = (rows: number) => t('table.rowCount', rows)
  let percentFormat: { locale: string; format: Intl.NumberFormat } | undefined
  const percent = (fraction: number) => {
    const tag = locale()
    if (percentFormat?.locale !== tag) percentFormat = { locale: tag, format: new Intl.NumberFormat(tag, { style: 'percent', maximumFractionDigits: 0 }) }
    return percentFormat.format.format(fraction)
  }
  const uploadReason = Object.fromEntries(Object.keys(messages.upload.reason).map(code => [code, t(`upload.reason.${code}`)])) as WritingViewLabels['uploadReason']
  return { ...strings as Omit<WritingViewLabels, 'rowCount' | 'tableSize' | 'imageNotFound' | 'videoNotFound' | 'couldNotLoadImage' | 'couldNotLoadVideo' | 'youtubeVideo'
    | 'dropToUpload' | 'uploadFailed' | 'uploadReason' | 'uploadRetry' | 'remove' | 'notAdded' | 'notInserted' | 'percent' | 'dateTime'>, rowCount,
    tableSize: (rows, columns) => t('table.size', { rows: rowCount(rows), columns: t('table.columnCount', columns) }),
    imageNotFound: name => t('media.imageNotFound', { name }), videoNotFound: name => t('media.videoNotFound', { name }),
    couldNotLoadImage: name => t('media.couldNotLoadImage', { name }), couldNotLoadVideo: name => t('media.couldNotLoadVideo', { name }),
    youtubeVideo: title => t('media.youtubeVideo', { title }),
    dropToUpload: t('upload.dropToUpload'), uploadFailed: reason => t('upload.failed', { reason }), uploadReason,
    uploadRetry: t('upload.retry'), remove: t('upload.remove'), notAdded: name => t('upload.notAdded', { name }),
    notInserted: name => t('upload.notInserted', { name }), percent, dateTime: value => formatDateTime(value, locale()) }
}
