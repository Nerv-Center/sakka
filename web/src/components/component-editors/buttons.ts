import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'style', label: 'Style', icon: 'i-carbon-paint-brush' },
]

export const DEPTHS = ['flat', 'subtle', 'raised'] as const
export const BORDERS = ['none', 'hairline', 'visible'] as const

// Same values the build writes (button_shadow and chrome_border in
// engine/src/api/components.rs).
const SHADOW: Record<string, string> = {
  flat: 'none',
  subtle: '0 1px 2px rgb(0 0 0 / 8%)',
  raised: '0 2px 4px rgb(0 0 0 / 12%)',
}

const BORDER: Record<string, string> = {
  none: 'none',
  hairline: '1px solid color-mix(in srgb, var(--border) 50%, transparent)',
  visible: '1px solid var(--border)',
}

function applyAll(config: Record<string, string>, inject: InjectVarFn) {
  inject('--btn-shadow', SHADOW[config.depth ?? 'subtle'] ?? SHADOW.subtle!)
  inject('--btn-border', BORDER[config.borders ?? 'hairline'] ?? BORDER.hairline!)
}

export function onConfigChange(
  _key: string, _value: string, config: Record<string, string>,
  _post: PostFn, inject: InjectVarFn,
) {
  applyAll(config, inject)
}

export function syncPreview(config: Record<string, string>, _post: PostFn, inject: InjectVarFn) {
  applyAll(config, inject)
}
