/**
 * The reply to a post file request, shared by the syntax worker and the Worker stand-in tests use, so the two
 * cannot answer differently.
 */
import type { DocumentFileReply } from './types'

/** The post file module's `documentFile`: the file for a `DocumentDraft` as JSON, or a thrown reason. */
export type BuildPostFile = (draftJson: string) => string

/**
 * Loads the module with `load` and builds the file. A module that does not load throws an Error and a refused
 * draft is thrown as its reason; either becomes the reply's error.
 */
export async function documentFileReply(id: number, draftJson: string,
  load: () => BuildPostFile | Promise<BuildPostFile>): Promise<DocumentFileReply> {
  try {
    const build = await load()
    return { id, file: build(draftJson) }
  } catch (error) {
    return { id, error: String(error) }
  }
}
