import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'style', label: 'Style', icon: 'i-carbon-paint-brush' },
  { key: 'image', label: 'Image', icon: 'i-carbon-image' },
]

const DEPTH_MAP: Record<string, [string, string]> = {
  flat:     ['none', 'none'],
  subtle:   ['0 1px 3px rgb(0 0 0 / 8%)', '0 4px 12px rgb(0 0 0 / 12%)'],
  elevated: ['0 2px 8px rgb(0 0 0 / 12%)', '0 8px 24px rgb(0 0 0 / 18%)'],
}

const BORDER_MAP: Record<string, string> = {
  none:     'none',
  hairline: '1px solid rgba(0,0,0,0.06)',
  visible:  '1px solid #e5e5e5',
}

function applyAll(config: Record<string, string>, inject: InjectVarFn) {
  const [s, sl] = DEPTH_MAP[config.depth ?? 'subtle'] ?? DEPTH_MAP.subtle!
  inject('--shadow', s)
  inject('--shadow-lg', sl)

  inject('--card-border', BORDER_MAP[config.borders ?? 'hairline'] ?? BORDER_MAP.hairline!)
}

export function onConfigChange(
  _key: string, _value: string, config: Record<string, string>,
  _post: PostFn, inject: InjectVarFn,
) {
  applyAll(config, inject)
}

export function syncPreview(
  config: Record<string, string>, _post: PostFn, inject: InjectVarFn,
) {
  applyAll(config, inject)
}
