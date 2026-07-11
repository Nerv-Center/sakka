import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'style', label: 'Style', icon: 'i-sakka-figure' },
]

export function onConfigChange(
  key: string, value: string, config: Record<string, string>,
  post: PostFn, _inject: InjectVarFn,
) {
  if (key === 'style') {
    post({ type: 'set-figure-style', value: value === 'none' ? '' : value })
  }
  if (key === 'caption_align') {
    post({ type: 'set-caption-align', value })
  }
}

export function syncPreview(
  config: Record<string, string>, post: PostFn, _inject: InjectVarFn,
) {
  const style = config.style ?? 'none'
  post({ type: 'set-figure-style', value: style === 'none' ? '' : style })
  post({ type: 'set-caption-align', value: config.caption_align ?? 'center' })
}
