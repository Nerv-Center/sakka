import { ref } from 'vue'

// Module-level reactive state — shared across all callers
const locale = ref<string | null>(null)

/** Curated locale list for the settings picker. */
export const LOCALE_OPTIONS = [
  { slug: '', name: 'Auto (browser default)' },
  { slug: 'en-US', name: 'English (US) — Feb 19, 2026' },
  { slug: 'en-GB', name: 'English (UK) — 19 Feb 2026' },
  { slug: 'de-DE', name: 'Deutsch — 19. Feb. 2026' },
  { slug: 'fr-FR', name: 'Français — 19 févr. 2026' },
  { slug: 'es-ES', name: 'Español — 19 feb 2026' },
  { slug: 'pt-BR', name: 'Português (BR) — 19 de fev. de 2026' },
  { slug: 'it-IT', name: 'Italiano — 19 feb 2026' },
  { slug: 'nl-NL', name: 'Nederlands — 19 feb 2026' },
  { slug: 'sv-SE', name: 'Svenska — 19 feb. 2026' },
  { slug: 'nb-NO', name: 'Norsk — 19. feb. 2026' },
  { slug: 'da-DK', name: 'Dansk — 19. feb. 2026' },
  { slug: 'fi-FI', name: 'Suomi — 19. helmi 2026' },
  { slug: 'pl-PL', name: 'Polski — 19 lut 2026' },
  { slug: 'ru-RU', name: 'Русский — 19 февр. 2026' },
  { slug: 'uk-UA', name: 'Українська — 19 лют. 2026' },
  { slug: 'ja-JP', name: '日本語 — 2026年2月19日' },
  { slug: 'ko-KR', name: '한국어 — 2026. 2. 19.' },
  { slug: 'zh-CN', name: '中文 (简体) — 2026年2月19日' },
  { slug: 'zh-TW', name: '中文 (繁體) — 2026年2月19日' },
  { slug: 'ar-SA', name: 'العربية — ١٩ فبراير ٢٠٢٦' },
  { slug: 'hi-IN', name: 'हिन्दी — 19 फ़र॰ 2026' },
  { slug: 'tr-TR', name: 'Türkçe — 19 Şub 2026' },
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

export function useLocale() {
  function setLocale(l: string | null) {
    locale.value = l || null
  }

  /** Effective locale for Intl APIs (undefined = browser default). */
  function effectiveLocale(): string | undefined {
    return locale.value || undefined
  }

  /** Get a translated UI label. */
  function t(key: string): string {
    const lang = (locale.value || navigator.language || 'en').split('-')[0]
    return LABELS[lang]?.[key] ?? LABELS.en[key] ?? key
  }

  /** Format a YYYY-MM-DD or ISO date string as a short locale date. */
  function formatDate(dateStr: string): string {
    const d = new Date(dateStr.length === 10 ? dateStr + 'T00:00' : dateStr)
    return d.toLocaleDateString(effectiveLocale(), {
      month: 'short', day: 'numeric', year: 'numeric',
    })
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

  return { locale, setLocale, t, formatDate, formatRelative }
}
