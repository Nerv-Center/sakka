// Plain-language vocabulary for the visual card editor.
//
// The engine speaks in enums — `CardRegion` (where a slot lands in the card's
// layout) and `CardSource` (which allowlisted space field fills it). Those
// names are the safety contract (a card can only surface fields Sakka ships),
// but they're jargon. This module is the single place that translates each
// enum into prose the editor shows, so no raw `card_label` / `eyebrow` ever
// reaches a user. Keep these maps in sync with CARD_REGIONS / CARD_SOURCES.

import type { CardRegion, CardSource } from '@/api/client'

/** Region → the short badge worn at the top-left of a zone card. */
export const REGION_BADGE: Record<CardRegion, string> = {
  eyebrow: 'Kicker',
  body: 'Cover',
  title: 'Title',
  desc: 'Description',
  footer: 'Footer',
  meta: 'Meta',
  chrome: 'Chrome',
}

/** Region → a one-line description of where in the card it renders. */
export const REGION_DESC: Record<CardRegion, string> = {
  eyebrow: 'A small label above the card',
  body: "The space's face (image / video / nameplate)",
  title: 'The headline — often on a plaque straddling the cover',
  desc: 'A short tagline under the title',
  footer: 'A strip along the bottom of the card',
  meta: 'Secondary metadata (counts, dates, type)',
  chrome: 'Decorative frame around the whole card',
}

/** Source → the plain-language name shown as a zone's "what it shows". */
export const SOURCE_LABEL: Record<CardSource, string> = {
  card_label: 'Category label',
  visual: 'Space image',
  name: 'Space name',
  description: 'Tagline',
  post_count: 'Post count',
  latest_title: 'Latest post',
  space_type: 'Type',
  slug: 'Link',
  base_path: 'Link',
  latest_date: 'Latest date',
}

/** Friendly label for a region badge, with a safe fallback. */
export function regionBadge(region: CardRegion): string {
  return REGION_BADGE[region] ?? region
}

/** Friendly description for a region, with a safe fallback. */
export function regionDesc(region: CardRegion): string {
  return REGION_DESC[region] ?? ''
}

/** Friendly label for a source, with a safe fallback. */
export function sourceLabel(source: CardSource): string {
  return SOURCE_LABEL[source] ?? source
}

/** Which sources make sense for a given region. The cover zone surfaces the
 *  space's visual; text regions surface text fields. This narrows the pill
 *  palette so a zone only offers sensible choices — but every source stays in
 *  the global allowlist, so this is presentation, not a new gate. The first
 *  entry is the sensible default when a zone is added. */
export const REGION_SOURCES: Record<CardRegion, CardSource[]> = {
  eyebrow: ['card_label', 'space_type', 'name'],
  body: ['visual', 'name'],
  title: ['name', 'latest_title', 'card_label'],
  desc: ['description', 'latest_title'],
  // `slug` and `base_path` are the link-bearing fields (both labelled "Link").
  // They live in footer/meta respectively so each region offers only one, and
  // every allowlisted source stays reachable somewhere in the palettes.
  footer: ['post_count', 'latest_date', 'space_type', 'description', 'slug'],
  meta: ['post_count', 'latest_date', 'space_type', 'base_path'],
  chrome: ['name'],
}

/** The sources offered for a region's pill row (falls back to the one the slot
 *  already uses so an unusual existing config still shows its own value). */
export function sourcesForRegion(region: CardRegion, current: CardSource): CardSource[] {
  const base = REGION_SOURCES[region] ?? [current]
  return base.includes(current) ? base : [current, ...base]
}
