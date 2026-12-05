import { useI18n } from 'vue-i18n'
import { formatDate, formatDateTime, formatRelative } from '@/utils/time-format'

/**
 * Admin dates in the vue-i18n UI language, never the browser's.
 * A number is Unix seconds, a string anything `Date` parses. The language is
 * read on each call, so a language switch applies to dates already rendered.
 */
export function useUiDates() {
  const { locale } = useI18n()
  /** A bare YYYY-MM-DD is a calendar day, so it reads as local midnight rather than UTC. */
  const calendar = (value: number | string) => typeof value === 'string' && value.length === 10 ? `${value}T00:00` : value
  const seconds = (value: number | string) => typeof value === 'number' ? value : new Date(value).getTime() / 1000
  /** A missing or unreadable date shows nothing: Intl throws on an invalid date, which would blank the screen. */
  const readable = (value: number | string) => Number.isFinite(seconds(calendar(value)))
  return {
    date: (value: number | string) => readable(value) ? formatDate(calendar(value), locale.value) : '',
    dateTime: (value: number | string) => readable(value) ? formatDateTime(calendar(value), locale.value) : '',
    relative: (value: number | string) => readable(value) ? formatRelative(seconds(calendar(value)), Date.now(), locale.value) : '',
  }
}
