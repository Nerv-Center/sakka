// Moves the media and import offsets of a projection with a local edit, so they stay exact before the parse returns.
import type { ByteRange, MediaDetails, Projection } from './types'

/** Every offset in the details moved by `offset`, for a media node wholly before or after the edits. */
export function moveMedia(media: MediaDetails, offset: number): MediaDetails {
  if (offset === 0) return media
  const range = (value: ByteRange): ByteRange => ({ from: value.from + offset, to: value.to + offset })
  return { ...media, source: { ...media.source, valueRange: range(media.source.valueRange) },
    arguments: media.arguments.map(argument => ({ ...argument, range: range(argument.range), valueRange: range(argument.valueRange), removeRange: range(argument.removeRange) })),
    appendAt: media.appendAt + offset }
}

/** The projection-level insertion points and import range mapped through the edits; absent keys stay absent. */
export function moveProjectionOffsets(projection: Projection, point: (offset: number, assoc: -1 | 1) => number): Pick<Projection, 'tableInsertionEnd' | 'sakkaImport' | 'mediaInsertionEnd'> {
  const result: Pick<Projection, 'tableInsertionEnd' | 'sakkaImport' | 'mediaInsertionEnd'> = {}
  if (projection.tableInsertionEnd !== undefined) result.tableInsertionEnd = point(projection.tableInsertionEnd, 1)
  if (projection.mediaInsertionEnd !== undefined) result.mediaInsertionEnd = point(projection.mediaInsertionEnd, 1)
  const imported = projection.sakkaImport
  if (imported) result.sakkaImport = { ...imported, names: [...imported.names],
    range: { from: point(imported.range.from, 1), to: point(imported.range.to, -1) }, itemsEnd: point(imported.itemsEnd, -1) }
  return result
}
