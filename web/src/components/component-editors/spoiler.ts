import type { UiEditorGroup } from '../ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'blur',   label: 'Blur',   icon: 'i-sakka-blur-lines' },
  { key: 'box',    label: 'Box',    icon: 'i-carbon-stop-filled' },
  { key: 'mosaic', label: 'Mosaic', icon: 'i-carbon-opacity' },
  { key: 'text',   label: 'Text',   icon: 'i-carbon-text-font' },
]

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

export function onConfigChange(
  key: string, value: string, config: Record<string, string>,
  post: PostFn, inject: InjectVarFn,
) {
  const entry = CSS_VAR_MAP[key]
  if (entry) inject(entry[0], entry[1] ? `${value}px` : value)
  if (key === 'mosaic_block_size') post({ type: 'set-mosaic', size: value })
  if (key === 'censor_blur') post({ type: 'set-censor-blur', value })
  if (key === 'reveal_label') post({ type: 'set-label-text', text: value })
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
  const label = config.reveal_label
  if (label !== undefined) post({ type: 'set-label-text', text: label })
  inject('--spoiler-placeholder-image', getPlaceholderImageCss(config))
}

export function onGroupChange(group: string, post: PostFn) {
  post({ type: 'highlight', mode: group })
}
