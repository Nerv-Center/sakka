import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'style',  label: 'Style',  icon: 'i-carbon-paint-brush' },
  { key: 'labels', label: 'Labels', icon: 'i-carbon-text-font' },
]

export function onConfigChange(
  key: string, value: string, _config: Record<string, string>,
  post: PostFn, inject: InjectVarFn,
) {
  if (key === 'handle_color') inject('--compare-handle-color', value)
  if (key === 'handle_width') inject('--compare-handle-width', `${value}px`)
  if (key === 'show_labels') post({ type: 'set-compare-labels', value })
}

export function syncPreview(
  config: Record<string, string>, post: PostFn, inject: InjectVarFn,
) {
  const color = config.handle_color
  if (color !== undefined) inject('--compare-handle-color', color)
  const width = config.handle_width
  if (width !== undefined) inject('--compare-handle-width', `${width}px`)
  const labels = config.show_labels
  if (labels !== undefined) post({ type: 'set-compare-labels', value: labels })
}
