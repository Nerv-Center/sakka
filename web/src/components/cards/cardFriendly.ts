// Plain-language vocabulary for the visual card editor.
//
// The engine speaks in enums — `CardRegion` (where a slot lands in the card's
// layout) and `CardSource` (which allowlisted space field fills it). Those
// names are the safety contract (a card can only surface fields Sakka ships),
// but they're jargon. This module is the single place that translates each
// enum into prose the editor shows, so no raw `card_label` / `eyebrow` ever
// reaches a user. Keep these maps in sync with CARD_REGIONS / CARD_SOURCES.

import type { CardRegion, CardSource, PostSource } from '@/api/client'

/** Either allowlist a slot's source may come from: a space field (cards) or a
 *  post field (sections). The structure/effects editors are parameterized over
 *  this union so one component serves both card and section authoring. */
export type EditorSource = CardSource | PostSource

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

/** Source → the plain-language name shown as a zone's "what it shows".
 *  Covers BOTH allowlists: the space fields a card surfaces and the post fields
 *  a section's per-item slot surfaces, so one map serves both editors. Keep in
 *  sync with CARD_SOURCES + POST_SOURCES. */
export const SOURCE_LABEL: Record<EditorSource, string> = {
  // Card sources (space fields)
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
  // Post sources (section per-item fields)
  title: 'Post title',
  summary: 'Summary',
  cover: 'Cover image',
  tags: 'Tags',
  date: 'Date',
  read_time: 'Read time',
  space_name: 'Space name',
}

/** Friendly label for a region badge, with a safe fallback. */
export function regionBadge(region: CardRegion): string {
  return REGION_BADGE[region] ?? region
}

/** Friendly description for a region, with a safe fallback. */
export function regionDesc(region: CardRegion): string {
  return REGION_DESC[region] ?? ''
}

/** Friendly label for a source (card or post), with a safe fallback. */
export function sourceLabel(source: EditorSource): string {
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

/** Section per-region post-field palettes — the section analogue of
 *  REGION_SOURCES. A section's slots surface POST fields (title, summary, …)
 *  rather than space fields, so the region→source mapping differs from cards.
 *  The first entry is the sensible default when a zone is added. Every
 *  POST_SOURCES value appears in at least one region so none is orphaned. */
export const SECTION_REGION_SOURCES: Record<CardRegion, PostSource[]> = {
  eyebrow: ['tags', 'space_name', 'date'],
  body: ['cover', 'title'],
  title: ['title', 'space_name'],
  desc: ['summary', 'title'],
  footer: ['date', 'read_time', 'tags', 'space_name'],
  meta: ['date', 'read_time', 'space_name'],
  chrome: ['title'],
}

/** The sources offered for a region's pill row (falls back to the one the slot
 *  already uses so an unusual existing config still shows its own value).
 *
 *  `palette` selects which region→source map to read: the card map (default)
 *  or the section map. This is the single parameterization point that lets the
 *  structure editor serve both card and section authoring — the offered set is
 *  still presentation, never a new gate (every value stays in the global
 *  allowlist the editor was handed). */
export function sourcesForRegion(
  region: CardRegion,
  current: EditorSource,
  palette: Record<CardRegion, EditorSource[]> = REGION_SOURCES,
): EditorSource[] {
  const base = palette[region] ?? [current]
  return base.includes(current) ? base : [current, ...base]
}
