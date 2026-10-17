import type { PageSection } from '@/api/page-editor'
import type { SectionTypeDef } from '@/api/generated'

export interface SectionEntry {
  section: PageSection
  siblings: PageSection[]
  index: number
  depth: number
  parentId?: string
}

export function sectionEntries(sections: PageSection[], depth = 0, parentId?: string): SectionEntry[] {
  return sections.flatMap((section, index) => [
    { section, siblings: sections, index, depth, parentId },
    ...(depth < 2 ? section.type === 'tabs'
      ? section.tabs.flatMap(tab => sectionEntries(tab.sections, depth + 1, section.id))
      : section.type === 'group' ? sectionEntries(section.sections, depth + 1, section.id) : [] : []),
  ])
}

export function createPageSection(type: SectionTypeDef): PageSection {
  const defaults = Object.fromEntries(type.fields.filter(f => f.default !== undefined).map(f => [f.name, JSON.parse(JSON.stringify(f.default))]))
  return { ...defaults, type: type.name, id: `${type.name}-${crypto.randomUUID()}`, name: type.label,
    css: '', css_enabled: true, script: null, script_enabled: true, style: '', reveal: 'none',
    band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' } } as PageSection
}

export function duplicatePageSection(source: PageSection): PageSection {
  const copy: PageSection = JSON.parse(JSON.stringify(source))
  for (const { section } of sectionEntries([copy])) section.id = `${section.type}-${crypto.randomUUID()}`
  copy.name = `${source.name} (copy)`
  return copy
}
