import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'blur',   label: 'Blur',   icon: 'i-sakka-blur-lines' },
  { key: 'box',    label: 'Box',    icon: 'i-carbon-stop-filled' },
  { key: 'mosaic', label: 'Mosaic', icon: 'i-carbon-opacity' },
  { key: 'text',   label: 'Label',  icon: 'i-carbon-text-font' },
]

export type PresetKey = 'spoiler' | 'nsfw' | 'content_warning' | 'answer' | 'hidden' | 'custom'

export interface PresetDef {
  key: PresetKey
  label: string
  icon: string
  translations: Record<string, string>
}

export const PRESETS: PresetDef[] = [
  {
    key: 'spoiler', label: 'Spoiler', icon: '⚠️',
    translations: {
      en: '⚠ Spoiler — click to reveal',
      ja: '⚠ ネタバレ — クリックで表示',
      fr: '⚠ Spoiler — cliquez pour révéler',
      de: '⚠ Spoiler — klicken zum Aufdecken',
      es: '⚠ Spoiler — haz clic para revelar',
      ko: '⚠ 스포일러 — 클릭하여 표시',
      zh: '⚠ 剧透 — 点击显示',
      pt: '⚠ Spoiler — clique para revelar',
      it: '⚠ Spoiler — clicca per rivelare',
      ru: '⚠ Спойлер — нажмите, чтобы показать',
    },
  },
  {
    key: 'nsfw', label: 'NSFW', icon: '🔞',
    translations: {
      en: '🔞 NSFW — click to reveal',
      ja: '🔞 閲覧注意 — クリックで表示',
      fr: '🔞 NSFW — cliquez pour révéler',
      de: '🔞 NSFW — klicken zum Aufdecken',
      es: '🔞 NSFW — haz clic para revelar',
      ko: '🔞 열람주의 — 클릭하여 표시',
      zh: '🔞 不适宜工作场合 — 点击显示',
      pt: '🔞 NSFW — clique para revelar',
      it: '🔞 NSFW — clicca per rivelare',
      ru: '🔞 18+ — нажмите, чтобы показать',
    },
  },
  {
    key: 'content_warning', label: 'Content warning', icon: '🛡️',
    translations: {
      en: '🛡️ Content Warning — click to reveal',
      ja: '🛡️ コンテンツ警告 — クリックで表示',
      fr: '🛡️ Avertissement — cliquez pour révéler',
      de: '🛡️ Inhaltswarnung — klicken zum Aufdecken',
      es: '🛡️ Advertencia — haz clic para revelar',
      ko: '🛡️ 콘텐츠 경고 — 클릭하여 표시',
      zh: '🛡️ 内容警告 — 点击显示',
      pt: '🛡️ Aviso de conteúdo — clique para revelar',
      it: '🛡️ Avviso contenuto — clicca per rivelare',
      ru: '🛡️ Предупреждение — нажмите, чтобы показать',
    },
  },
  {
    key: 'answer', label: 'Answer', icon: '💡',
    translations: {
      en: '💡 Answer — click to reveal',
      ja: '💡 答え — クリックで表示',
      fr: '💡 Réponse — cliquez pour révéler',
      de: '💡 Antwort — klicken zum Aufdecken',
      es: '💡 Respuesta — haz clic para revelar',
      ko: '💡 정답 — 클릭하여 표시',
      zh: '💡 答案 — 点击显示',
      pt: '💡 Resposta — clique para revelar',
      it: '💡 Risposta — clicca per rivelare',
      ru: '💡 Ответ — нажмите, чтобы показать',
    },
  },
  {
    key: 'hidden', label: 'Hidden', icon: '👁️',
    translations: {
      en: '👁️ Hidden — click to reveal',
      ja: '👁️ 非表示 — クリックで表示',
      fr: '👁️ Masqué — cliquez pour révéler',
      de: '👁️ Versteckt — klicken zum Aufdecken',
      es: '👁️ Oculto — haz clic para revelar',
      ko: '👁️ 숨김 — 클릭하여 표시',
      zh: '👁️ 已隐藏 — 点击显示',
      pt: '👁️ Oculto — clique para revelar',
      it: '👁️ Nascosto — clicca per rivelare',
      ru: '👁️ Скрыто — нажмите, чтобы показать',
    },
  },
  {
    key: 'custom', label: 'Custom', icon: '✏️',
    translations: {},
  },
]

export const ICON_OPTIONS = ['⚠️', '👁️', '🔒', '🛡️', '🔞', '💡', '🔥', '']

export const LANGUAGES = [
  { code: 'en', label: 'English' },
  { code: 'ja', label: '日本語' },
  { code: 'fr', label: 'Français' },
  { code: 'de', label: 'Deutsch' },
  { code: 'es', label: 'Español' },
  { code: 'ko', label: '한국어' },
  { code: 'zh', label: '中文' },
  { code: 'pt', label: 'Português' },
  { code: 'it', label: 'Italiano' },
  { code: 'ru', label: 'Русский' },
]

/** Resolve the current translations map from config state. */
export function resolveTranslations(config: Record<string, string>): Record<string, string> {
  const preset = (config.reveal_preset ?? 'spoiler') as PresetKey
  const raw = config.reveal_translations ?? '{}'

  if (preset !== 'custom') {
    const def = PRESETS.find(p => p.key === preset)
    return def ? { ...def.translations } : {}
  }

  try {
    return JSON.parse(raw)
  } catch {
    return {}
  }
}

export const PATTERN_CSS: Record<string, string> = {
  none:       'none',
  stripes:    'repeating-linear-gradient(-45deg, transparent 0, transparent 6px, rgba(255,255,255,.2) 6px, rgba(255,255,255,.2) 8px)',
  crosshatch: 'repeating-linear-gradient(0deg, transparent 0, transparent 8px, rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px), repeating-linear-gradient(90deg, transparent 0, transparent 8px, rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px)',
  dots:       "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='12'%3E%3Ccircle cx='6' cy='6' r='2.5' fill='rgba(255,255,255,.25)'/%3E%3C/svg%3E\")",
}

export function getPlaceholderImageCss(config: Record<string, string>): string {
  const pattern = config.placeholder_pattern ?? 'none'
  const image = config.placeholder_image ?? ''
  if (pattern === 'image' && image) return `url("${image}")`
  return PATTERN_CSS[pattern] ?? 'none'
}

const CSS_VAR_MAP: Record<string, [string, boolean]> = {
  blur_amount:    ['--spoiler-blur', true],
  placeholder_bg: ['--spoiler-placeholder-bg', false],
  placeholder_fg: ['--spoiler-placeholder-fg', false],
}

/** Get the display label for the current locale preview. */
function previewLabel(config: Record<string, string>): string {
  const translations = resolveTranslations(config)
  return translations.en || Object.values(translations)[0] || '…'
}

export function onConfigChange(
  key: string, value: string, config: Record<string, string>,
  post: PostFn, inject: InjectVarFn,
) {
  const entry = CSS_VAR_MAP[key]
  if (entry) inject(entry[0], entry[1] ? `${value}px` : value)
  if (key === 'mosaic_block_size') post({ type: 'set-mosaic', size: value })
  if (key === 'censor_blur') post({ type: 'set-censor-blur', value })
  if (key === 'reveal_label' || key === 'reveal_preset' || key === 'reveal_translations') {
    post({ type: 'set-label-text', text: previewLabel(config) })
  }
  if (key === 'placeholder_pattern' || key === 'placeholder_image') {
    inject('--spoiler-placeholder-image', getPlaceholderImageCss(config))
  }
}

export function syncPreview(
  config: Record<string, string>, post: PostFn, inject: InjectVarFn,
) {
  for (const [key, [varName, isBlur]] of Object.entries(CSS_VAR_MAP)) {
    const val = config[key]
    if (val !== undefined) inject(varName, isBlur ? `${val}px` : val)
  }
  const mosaicSize = config.mosaic_block_size
  if (mosaicSize !== undefined) post({ type: 'set-mosaic', size: mosaicSize })
  const censorBlur = config.censor_blur
  if (censorBlur !== undefined) post({ type: 'set-censor-blur', value: censorBlur })
  post({ type: 'set-label-text', text: previewLabel(config) })
  inject('--spoiler-placeholder-image', getPlaceholderImageCss(config))
}

export function onGroupChange(group: string, post: PostFn) {
  post({ type: 'highlight', mode: group })
}
