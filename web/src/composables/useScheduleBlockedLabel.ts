import { formatDateTime } from '@/utils/time-format'
import { usePostPageI18n } from './usePostPageI18n'

/**
 * The label of a post whose schedule is blocked, with the blocked time when `time` gives one that can be read.
 * Local messages load once per component, so a component that calls `usePostPageI18n` itself passes its result.
 */
export function useScheduleBlockedLabel({ t, dateLocale }: Pick<ReturnType<typeof usePostPageI18n>, 't' | 'dateLocale'> = usePostPageI18n()) {
  return (time?: string | null): string => {
    const state = t('settings.scheduleBlocked')
    if (!time || Number.isNaN(Date.parse(time))) return state
    return t('settings.scheduleLine', { state, dueAt: formatDateTime(time, dateLocale.value) })
  }
}
