import type { Component } from 'vue'

export type BlockZone = 'header' | 'panel'

export interface EditorBlockDef {
  key: string
  label: string
  icon: string
  component: () => Promise<{ default: Component }>
  allowedZones: BlockZone[]
  defaultZone: BlockZone
  defaultOrder: number
  hideable: boolean
}

export const EDITOR_BLOCKS: EditorBlockDef[] = [
  {
    key: 'location',
    label: 'Location',
    icon: 'i-carbon-folder',
    component: () => import('../components/editor/LocationBlock.vue'),
    allowedZones: ['header'],
    defaultZone: 'header',
    defaultOrder: 0,
    hideable: false,
  },
  {
    key: 'title',
    label: 'Title',
    icon: 'i-carbon-text-bold',
    component: () => import('../components/editor/TitleBlock.vue'),
    allowedZones: ['header'],
    defaultZone: 'header',
    defaultOrder: 1,
    hideable: false,
  },
  {
    key: 'summary',
    label: 'Summary',
    icon: 'i-carbon-text-short-paragraph',
    component: () => import('../components/editor/SummaryBlock.vue'),
    allowedZones: ['header', 'panel'],
    defaultZone: 'header',
    defaultOrder: 2,
    hideable: true,
  },
  {
    key: 'tags',
    label: 'Tags',
    icon: 'i-carbon-tag',
    component: () => import('../components/editor/TagsBlock.vue'),
    allowedZones: ['header', 'panel'],
    defaultZone: 'header',
    defaultOrder: 3,
    hideable: true,
  },
  {
    key: 'publishing',
    label: 'Publish',
    icon: 'i-carbon-send',
    component: () => import('../components/editor/PublishingBlock.vue'),
    allowedZones: ['header', 'panel'],
    defaultZone: 'panel',
    defaultOrder: 0,
    hideable: true,
  },
  {
    key: 'library',
    label: 'Library',
    icon: 'i-carbon-code',
    component: () => import('../components/editor/LibraryBlock.vue'),
    allowedZones: ['panel'],
    defaultZone: 'panel',
    defaultOrder: 1,
    hideable: true,
  },
]
