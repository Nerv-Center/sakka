import type { Component } from 'vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'

export type PostFn = (msg: object) => void
export type InjectVarFn = (name: string, value: string) => void

export interface ComponentEditor {
  groups: UiEditorGroup[]
  component: Component
  syncPreview(config: Record<string, string>, post: PostFn, inject: InjectVarFn): void
  onConfigChange(key: string, value: string, config: Record<string, string>, post: PostFn, inject: InjectVarFn): void
  onGroupChange?(group: string, post: PostFn, inject: InjectVarFn): void
}
