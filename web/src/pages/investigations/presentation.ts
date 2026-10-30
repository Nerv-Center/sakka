import type { InvestigationRecord } from '@/api/investigations'

export const formatTime = (seconds: number | null | undefined) => seconds == null ? '—' : new Date(seconds * 1000).toLocaleString()
export const formatRemaining = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
export const formatEnd = (grant: InvestigationRecord) => formatTime(grant.ended_at ?? (grant.status === 'expired' ? grant.expires_at : null))
