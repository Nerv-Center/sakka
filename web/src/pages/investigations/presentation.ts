export const formatTime = (seconds: number | null | undefined) => seconds == null ? '—' : new Date(seconds * 1000).toLocaleString()
export const formatRemaining = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
