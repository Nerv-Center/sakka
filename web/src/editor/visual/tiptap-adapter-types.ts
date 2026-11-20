/** What the writing view's adapter offers its host, and the options the host gives it. */
import type { ParsedTable } from './clipboard'
import type { MediaItem, PasteMode } from './editor-host'
import type { MediaChange, MediaControlState } from './media-edit'
import type { MediaInsert } from './media-insert'
import type { InsertResult } from './media-uploads'
import type { SourceCommand } from './source-commands'
import type { VisualFrame } from './tiptap-presentation'
import type { EditRejected, RawSelection } from './document-types'
import type { ByteRange, ImportProvenance, TableCommand, TableSelection } from './types'

export type VisualCommand = { kind: 'paragraph' | 'break' } | { kind: 'heading'; level: 0 | 1 | 2 | 3 } | { kind: 'link'; href: string }
  | { kind: 'inlineMark'; mark: 'strong' | 'emphasis'; action: 'add' | 'remove' | 'toggle' } | { kind: 'inlineMark'; mark: 'code'; action: 'add' | 'remove' }
export interface VisualEditorAdapter {
  destroy(): void; updateProjection(): boolean; readonly composing: boolean; settled(): Promise<void>
  run(command: VisualCommand): boolean; undo(): boolean; redo(): boolean
  /** The selected text as the writer reads it, with blocks joined by line breaks. */
  selectedText(): string
  /**
   * Links the selection to `href`, first replacing it with `text` when that differs from the selected text, through
   * the same planners as typing and `run({ kind: 'link' })`. False, with the refusal reported, when either step is refused.
   */
  link(href: string, text: string): Promise<boolean>
  selection(): RawSelection | undefined; restoreSelection(selection: RawSelection): boolean
  requestSource(block: number, inline?: number): ByteRange | undefined
  tableSelection(block?: number): TableSelection | undefined; table(command: TableCommand, block?: number): boolean; pasteTable(input: ParsedTable): boolean; importTable(input: ParsedTable, provenance?: ImportProvenance): boolean
  insertMedia(insert: MediaInsert): boolean
  /**
   * Inserts an uploaded file as a `#media` block before the first block starting at or after raw offset `at`,
   * as its own undo step, leaving the writer's selection where it is: `writer` when given, such as the Typst
   * view's caret, otherwise this view's. `'retry'` while a composition runs or the view waits for a parse;
   * `'refused'`, also reported, when the source does not allow it.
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
  /** Resolves once the installed view is at the session's revision and no composition runs; at once when it already is. */
  current(): Promise<void>
  /**
   * Runs a toolbar list, quote, rule or snippet command at raw `selected` as its own undo step, through the same
   * guards as every other edit. In an empty block where no paragraph starts, the command first writes the
   * missing paragraph breaks and acts on that new line. Refusals are reported.
   */
  sourceCommand(command: SourceCommand, selected: RawSelection): boolean
  /** Focuses the view, or once the pending parse makes it editable again; `'start'` first puts the caret at the start of the body. */
  focus(at?: 'start'): void
}
export type VisualEditorOptions = { onRejected?: (error: EditRejected) => void; onCompositionChange?: (active: boolean) => void; pasteMode?: () => PasteMode
  /** Files pasted as files, and the raw offset after the block holding the caret, where they go. */
  onPasteFiles?: (files: File[], at: number, html: string) => void }
