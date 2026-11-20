/** What the writing view's adapter offers its host, and the options the host gives it. */
import type { ParsedTable } from './clipboard'
import type { MediaItem, PasteMode } from './editor-host'
import type { MediaChange, MediaControlState } from './media-edit'
import type { MediaInsert } from './media-insert'
import type { InsertResult } from './media-uploads'
import type { Discarded } from './held-input'
import type { SourceCommand } from './source-commands'
import type { VisualFrame } from './tiptap-presentation'
import type { EditRejected, RawSelection } from './document-types'
import type { ByteRange, ImportProvenance, TableCommand, TableSelection } from './types'

export type VisualCommand = { kind: 'paragraph' | 'break' } | { kind: 'heading'; level: 0 | 1 | 2 | 3 } | { kind: 'link'; href: string }
  | { kind: 'inlineMark'; mark: 'strong' | 'emphasis'; action: 'add' | 'remove' | 'toggle' } | { kind: 'inlineMark'; mark: 'code'; action: 'add' | 'remove' }
/**
 * Keys, text, pastes, pointer selections and commands that arrive while the view waits for a parse of an earlier
 * change, or while a composition runs, are held and applied in the order they were sent once the parse arrives.
 * A command returns true when it was applied or held; a held one that is refused later is reported then.
 */
export interface VisualEditorAdapter {
  destroy(): void; updateProjection(): boolean; readonly composing: boolean; settled(): Promise<void>
  /** Resolves once no composition runs and no input is held: everything sent so far has reached the session or was refused. */
  flushed(): Promise<void>
  run(command: VisualCommand): boolean; undo(): boolean; redo(): boolean
  /** The selected text as the writer reads it, with blocks joined by line breaks. */
  selectedText(): string
  /**
   * Links the selection to `href`, first replacing it with `text` when that differs from the selected text, through
   * the same planners as typing and `run({ kind: 'link' })`. The link waits for the parse of the new text; the
   * promise does not. False, with the refusal reported, when a step is refused before it resolves.
   */
  link(href: string, text: string): Promise<boolean>
  selection(): RawSelection | undefined; restoreSelection(selection: RawSelection): boolean
  requestSource(block: number, inline?: number): ByteRange | undefined
  tableSelection(block?: number): TableSelection | undefined; table(command: TableCommand, block?: number): boolean; pasteTable(input: ParsedTable): boolean; importTable(input: ParsedTable, provenance?: ImportProvenance): boolean
  insertMedia(insert: MediaInsert): boolean
  /**
   * Inserts an uploaded file as a `#media` block before the first block starting at or after raw offset `at`,
   * as its own undo step, leaving the writer's selection where it is: `writer` when given, such as the Typst
   * view's caret, otherwise this view's. `'retry'` while a composition runs, input is held or the view waits for
   * a parse; `'refused'`, also reported, when the source does not allow it.
   */
  insertMediaBefore(item: MediaItem, at: number, writer?: RawSelection): InsertResult
  /** The offset in the session's body after the top-level block holding the caret; undefined, reported as rejected, when no block holds it. */
  afterCaret(): number | undefined
  /** The installed frame. */
  readonly frame: VisualFrame
  /** Maps a raw offset in the installed frame to the session's body, through the changes the frame does not show yet. */
  rawFromFrame(offset: number): number
  /** Rewrites one argument of the image at `block`, or its source. */
  changeMedia(block: number, change: MediaChange): boolean
  /** Deletes the media block at `block`. */
  removeMedia(block: number): boolean
  /** The controls of the `#media` image at `block` in the installed view, or undefined for any other block. */
  mediaState(block: number): MediaControlState | undefined
  /** Resolves once the installed view is at the session's revision, no composition runs and no input is held; at once when it already is. */
  current(): Promise<void>
  /**
   * Runs a toolbar list, quote, rule or snippet command at raw `selected` as its own undo step, through the same
   * guards as every other edit. In an empty block where no paragraph starts, the command first writes the
   * missing paragraph breaks and acts on that new line. Refusals are reported. Held behind other input, it runs
   * at the view's selection once that input is applied, which is where the writer's caret is then.
   */
  sourceCommand(command: SourceCommand, selected: RawSelection): boolean
  /** Focuses the view, or once the first parse makes it editable; `'start'` first puts the caret at the start of the body. */
  focus(at?: 'start'): void
}
export type VisualEditorOptions = { onRejected?: (error: EditRejected) => void; onCompositionChange?: (active: boolean) => void; pasteMode?: () => PasteMode
  /** Files pasted as files, and the raw offset after the block holding the caret, where they go. */
  onPasteFiles?: (files: File[], at: number, html: string) => void
  /** Held input dropped unapplied because the parse that arrived cannot be edited in this view. */
  onDiscarded?: (discarded: Discarded) => void
  /** True once input is held, false once none is: it was all applied, refused or dropped, or the view was destroyed. */
  onHeldChange?: (held: boolean) => void }
