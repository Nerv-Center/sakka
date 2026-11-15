/** A file size for people: bytes under 1000, then kilobytes or megabytes, 1000-based, with at most one decimal. */
export function formatFileSize(bytes: number, locale: string): string {
  const format = (value: number, unit: 'byte' | 'kilobyte' | 'megabyte') =>
    new Intl.NumberFormat(locale, { style: 'unit', unit, unitDisplay: 'short', maximumFractionDigits: 1 }).format(value)
  if (bytes < 1000) return format(bytes, 'byte')
  // 999 960 bytes rounds to 1000 kB, which reads better as 1 MB.
  if (Math.round(bytes / 100) / 10 < 1000) return format(bytes / 1000, 'kilobyte')
  return format(bytes / 1_000_000, 'megabyte')
}
