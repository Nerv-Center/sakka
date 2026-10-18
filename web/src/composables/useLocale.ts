import { ref } from 'vue'
import type { SiteConfig } from '@/api/types'

// Module-level reactive state — shared across all callers
const locale = ref<string | null>(null)
const dateFormat = ref<string>('short')

/** Curated locale list for the settings picker. */
export const LOCALE_OPTIONS = [
  { slug: '', name: 'Auto (browser default)' },
  { slug: 'en-US', name: 'English (US)' },
  { slug: 'en-GB', name: 'English (UK)' },
  { slug: 'de-DE', name: 'Deutsch' },
  { slug: 'fr-FR', name: 'Français' },
  { slug: 'es-ES', name: 'Español' },
  { slug: 'pt-BR', name: 'Português (BR)' },
  { slug: 'it-IT', name: 'Italiano' },
  { slug: 'nl-NL', name: 'Nederlands' },
  { slug: 'sv-SE', name: 'Svenska' },
  { slug: 'nb-NO', name: 'Norsk' },
  { slug: 'da-DK', name: 'Dansk' },
  { slug: 'fi-FI', name: 'Suomi' },
  { slug: 'pl-PL', name: 'Polski' },
  { slug: 'ru-RU', name: 'Русский' },
  { slug: 'uk-UA', name: 'Українська' },
  { slug: 'ja-JP', name: '日本語' },
  { slug: 'ko-KR', name: '한국어' },
  { slug: 'zh-CN', name: '中文 (简体)' },
  { slug: 'zh-TW', name: '中文 (繁體)' },
  { slug: 'ar-SA', name: 'العربية' },
  { slug: 'hi-IN', name: 'हिन्दी' },
  { slug: 'tr-TR', name: 'Türkçe' },
]

/** UI labels keyed by language prefix. Falls back to English. */
const LABELS: Record<string, Record<string, string>> = {
  en: { created: 'Created' },
  de: { created: 'Erstellt' },
  fr: { created: 'Créé' },
  es: { created: 'Creado' },
  pt: { created: 'Criado' },
  it: { created: 'Creato' },
  nl: { created: 'Aangemaakt' },
  sv: { created: 'Skapad' },
  nb: { created: 'Opprettet' },
  da: { created: 'Oprettet' },
  fi: { created: 'Luotu' },
  pl: { created: 'Utworzono' },
  ru: { created: 'Создано' },
  uk: { created: 'Створено' },
  ja: { created: '作成日' },
  ko: { created: '작성일' },
  zh: { created: '创建于' },
  ar: { created: 'أُنشئ' },
  hi: { created: 'बनाया गया' },
  tr: { created: 'Oluşturulma' },
}

export const DATE_FORMAT_OPTIONS = [
  { slug: 'short', name: 'Short' },
  { slug: 'long', name: 'Long' },
  { slug: 'numeric', name: 'Numeric' },
  { slug: 'iso', name: 'ISO' },
]

/** Shared date formatting for content and settings examples. */
export function formatDateForLocale(dateStr: string, locale: string | null, style: string): string {
  const d = new Date(dateStr.length === 10 ? dateStr + 'T00:00' : dateStr)
  switch (style) {
    case 'long':
      return d.toLocaleDateString(locale || undefined, { month: 'long', day: 'numeric', year: 'numeric' })
    case 'numeric':
      return d.toLocaleDateString(locale || undefined, { year: 'numeric', month: 'numeric', day: 'numeric' })
    case 'iso': {
      const pad = (n: number) => n.toString().padStart(2, '0')
      return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
    }
    default: // 'short'
      return d.toLocaleDateString(locale || undefined, { month: 'short', day: 'numeric', year: 'numeric' })
  }
}

export function useLocale() {
  /** Apply date preferences from an already loaded, public-safe site config. */
  function setSiteConfig(config: Pick<SiteConfig, 'locale' | 'date_format'>) {
    setLocale(config.locale ?? null)
    setDateFormat(config.date_format ?? null)
  }

  function setLocale(l: string | null) {
    locale.value = l || null
  }

  function setDateFormat(f: string | null) {
    dateFormat.value = f || 'short'
  }

  /** Effective locale for Intl APIs (undefined = browser default). */
  function effectiveLocale(): string | undefined {
    return locale.value || undefined
  }

  /** Get a translated UI label. */
  function t(key: string): string {
    const lang = (locale.value || navigator.language || 'en').split('-')[0] ?? 'en'
    return LABELS[lang]?.[key] ?? LABELS['en']![key] ?? key
  }

  /** Format a YYYY-MM-DD or ISO date string using the chosen format + locale. */
  function formatDate(dateStr: string): string {
    return formatDateForLocale(dateStr, locale.value, dateFormat.value)
  }

  /** Relative time ("5m ago") with locale date fallback after 7 days. */
  function formatRelative(iso: string): string {
    const date = new Date(iso)
    const diff = Date.now() - date.getTime()
    const mins = Math.floor(diff / 60000)
    if (mins < 1) return 'Just now'
    if (mins < 60) return `${mins}m ago`
    const hours = Math.floor(mins / 60)
    if (hours < 24) return `${hours}h ago`
    const days = Math.floor(hours / 24)
    if (days < 7) return `${days}d ago`
    return date.toLocaleDateString(effectiveLocale())
  }

  return { locale, dateFormat, setLocale, setDateFormat, setSiteConfig, t, formatDate, formatRelative }
}
