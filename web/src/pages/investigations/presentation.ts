import type { InvestigationRecord } from '@/api/investigations'
import { formatDateTime } from '@/utils/time-format'

export const formatTime = (seconds: number | null | undefined, locale: string) => seconds == null ? '—' : formatDateTime(seconds, locale)
export const formatRemaining = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
export const formatEnd = (grant: InvestigationRecord, locale: string) => formatTime(grant.ended_at ?? (grant.status === 'expired' ? grant.expires_at : null), locale)
