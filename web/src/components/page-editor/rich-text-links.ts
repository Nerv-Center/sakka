import type { LinkDestination } from '@/api/generated'
import type { PageSection } from '@/api/page-editor'
import { LinkDestination as LinkSchema } from '@/api/generated'
import { Value } from '@sinclair/typebox/value'

export type TextLinks = Record<string, LinkDestination>
const markerPrefix = '#sakka-link-'
function markers(body: string): string[] {
  const template = document.createElement('template')
  template.innerHTML = body
  return [...template.content.querySelectorAll('a[href]')].flatMap(anchor => {
    const href = anchor.getAttribute('href')!
    return href.startsWith(markerPrefix) ? [href.slice(markerPrefix.length)] : []
  })
}
export function validateTextLinks(body: string, links: TextLinks): boolean {
  return markers(body).every(id => /^[A-Za-z0-9_-]{1,128}$/.test(id) && !['__proto__', 'constructor', 'prototype'].includes(id)
    && Object.hasOwn(links, id) && Value.Check(LinkSchema, links[id]))
}
export function retainTextLinks(bodies: string[], links: TextLinks): TextLinks {
  const used = new Set(bodies.flatMap(markers))
  return Object.fromEntries(Object.entries(links).filter(([id]) => used.has(id)))
}
export function pruneSectionLinks(section: PageSection) {
  if (!section.links) return
  const bodies = section.type === 'text' || section.type === 'buttons' ? [section.body] : section.type === 'carousel' ? section.slides.map(slide => slide.body) : []
  section.links = retainTextLinks(bodies, section.links)
}
