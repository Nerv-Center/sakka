import type { Component } from 'vue'

import LocationBlock from '../components/editor/LocationBlock.vue'
import TitleBlock from '../components/editor/TitleBlock.vue'
import SummaryBlock from '../components/editor/SummaryBlock.vue'
import TagsBlock from '../components/editor/TagsBlock.vue'
import PublishingBlock from '../components/editor/PublishingBlock.vue'
import LibraryBlock from '../components/editor/LibraryBlock.vue'
import LicenseBlock from '../components/editor/LicenseBlock.vue'
import CoverBlock from '../components/editor/CoverBlock.vue'

export type BlockZone = 'header' | 'panel'

export interface EditorBlockDef {
  key: string
  label: string
  icon: string
  component: Component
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
    component: LocationBlock,
    allowedZones: ['header'],
    defaultZone: 'header',
    defaultOrder: 0,
    hideable: false,
  },
  {
    key: 'title',
    label: 'Title',
    icon: 'i-carbon-text-bold',
    component: TitleBlock,
    allowedZones: ['header'],
    defaultZone: 'header',
    defaultOrder: 1,
    hideable: false,
  },
  {
    key: 'summary',
    label: 'Summary',
    icon: 'i-carbon-text-short-paragraph',
    component: SummaryBlock,
    allowedZones: ['header', 'panel'],
    defaultZone: 'header',
    defaultOrder: 2,
    hideable: true,
  },
  {
    key: 'tags',
    label: 'Tags',
    icon: 'i-carbon-tag',
    component: TagsBlock,
    allowedZones: ['header', 'panel'],
    defaultZone: 'header',
    defaultOrder: 3,
    hideable: true,
  },
  {
    key: 'publishing',
    label: 'Publish',
    icon: 'i-carbon-send',
    component: PublishingBlock,
    allowedZones: ['header', 'panel'],
    defaultZone: 'panel',
    defaultOrder: 0,
    hideable: true,
  },
  {
    key: 'license',
    label: 'License',
    icon: 'i-carbon-license',
    component: LicenseBlock,
    allowedZones: ['header', 'panel'],
    defaultZone: 'panel',
    defaultOrder: 1,
    hideable: true,
  },
  {
    key: 'cover',
    label: 'Cover',
    icon: 'i-carbon-image',
    component: CoverBlock,
    allowedZones: ['header', 'panel'],
    defaultZone: 'panel',
    defaultOrder: 2,
    hideable: true,
  },
  {
    key: 'library',
    label: 'Library',
    icon: 'i-carbon-code',
    component: LibraryBlock,
    allowedZones: ['panel'],
    defaultZone: 'panel',
    defaultOrder: 3,
    hideable: true,
  },
]
