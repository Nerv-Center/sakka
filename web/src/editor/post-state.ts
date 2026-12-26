/** Decides, without a server or a form on screen, what a save asks for and whether it may go out again after the post changed. */
import type { StoredState } from '@/composables/useEditorState'
import type { EditorForm } from './editor-form'

export interface SaveRequest {
  action?: 'draft' | 'publish' | 'schedule'
  renameTo?: string
  /** Schedules the post for this time, also when it is the blocked one. */
  newTime?: string
  /** The editor saves by itself, without a button. */
  isAutomatic?: boolean
  /** What the pressed button asks for, when this request only saves the text before that. */
  asked?: StoredState & { action: 'publish' | 'schedule' }
}

export type PostState = StoredState & { isBlocked: boolean }

/** Whether both times are in the same minute. The time field shows no seconds. */
export function isSameMinute(a: string, b: string): boolean {
  const minute = (time: string) => Math.floor(Date.parse(time) / 60_000)
  return a === b || minute(a) === minute(b)
}

/** The time that decides when the post is public. One that has passed counts as none: the scheduler removes it. */
export function dueTime({ draft, publishAt, isBlocked }: PostState): string | null {
  const isOver = !draft && !isBlocked && publishAt !== null && new Date(publishAt) <= new Date()
  return isOver ? null : publishAt || null
}

/** Whether both are the same point in time, or both none. */
function isSameTime(a: string | null, b: string | null): boolean {
  return a === b || (a !== null && b !== null && Date.parse(a) === Date.parse(b))
}

export function isSamePublication(a: PostState, b: PostState): boolean {
  return a.draft === b.draft && a.isBlocked === b.isBlocked && isSameTime(dueTime(a), dueTime(b))
}

/** What the request makes of the form `before`. */
export function prepare(before: EditorForm, { action, newTime }: SaveRequest, blockedTime: string | null, limitedEditing: boolean) {
  const sent = { ...before, tags: [...before.tags] }
  // The time of a blocked post says when to publish it, also after the server made it a draft.
  const time = blockedTime === null ? null : before.publishAt
  const hasOldTime = blockedTime !== null && time !== null && isSameMinute(time, blockedTime)
  const hasNewTime = time !== null && !hasOldTime && new Date(time) > new Date()
  if (action) sent.draft = action === 'draft'
  // A blocked draft leaves that state only for a time still to come, or for none. Any other time is not saved.
  // An administrator could not open the draft of another author without its blocked time.
  const staysBlocked = blockedTime !== null && (action === 'draft'
    ? limitedEditing || (before.draft && time !== null && !hasNewTime)
    : action === undefined && limitedEditing && time === null)
  // The time field shows no seconds, so an unchanged time keeps its stored text.
  if (newTime !== undefined) sent.publishAt = before.publishAt && isSameMinute(newTime, before.publishAt) ? before.publishAt : newTime
  else if (action === 'publish' || (action === 'draft' && !staysBlocked)) sent.publishAt = null
  else if (staysBlocked || hasOldTime) sent.publishAt = blockedTime
  return { before, sent, endsBlock: blockedTime !== null && (newTime !== undefined || sent.publishAt !== blockedTime) }
}

type Prepared = Pick<ReturnType<typeof prepare>, 'endsBlock'> & { sent: StoredState }

const VISIBILITIES = ['private', 'unlisted', 'public'], EVERYBODY = VISIBILITIES.indexOf('public')

/** Whether the post `now` is no draft, and is or will be readable by more people than with the visibility that was `known`. */
function isMoreVisible(now: PostState, known: PostState): boolean {
  return !now.draft && VISIBILITIES.indexOf(now.visibility) > VISIBILITIES.indexOf(known.visibility)
}

/** How far the post reaches once its time has come, as an index of `VISIBILITIES`. A draft reaches nobody, as a private post. */
function laterReadership(state: PostState): number {
  return state.draft || state.isBlocked ? 0 : VISIBILITIES.indexOf(state.visibility)
}

/** How far the post reaches at this moment, in the same way. */
function readership(state: PostState): number {
  return dueTime(state) === null ? laterReadership(state) : 0
}

/** Whether more people can read the post `now`, or can once its time has come, than when it was `known`. */
function hasMoreReaders(now: PostState, known: PostState): boolean {
  return readership(now) > readership(known) || laterReadership(now) > laterReadership(known)
}

/** What the post is once the request is stored. A post that keeps its block has the one of `state`. */
function outcome({ sent, endsBlock }: Prepared, state: PostState): PostState {
  return { draft: sent.draft, publishAt: sent.publishAt, visibility: sent.visibility, isBlocked: state.isBlocked && !endsBlock }
}

/**
 * Whether the automatic save may go out as `next` after the post had changed from `known` to `now`. It may not give the text to
 * more people, at once or at the publish time, than `first`, the automatic save before that, would have, or than `asked`, which is what the last button asked for
 * when it got no answer.
 */
export function mayRepeatAutomatically(first: Prepared, known: PostState, next: Prepared, now: PostState, asked: PostState | null): boolean {
  const result = outcome(next, now)
  return !hasMoreReaders(result, outcome(first, known)) || (asked !== null && !hasMoreReaders(result, asked))
}

/**
 * Whether the request of a button that was refused because the post had changed from `known` to `now` may go out again by
 * itself. `choseVisibility` says that the user changed the visibility in the form.
 */
export function maySendAgain(request: SaveRequest, { sent, endsBlock }: Prepared, known: PostState, now: PostState, choseVisibility: boolean): boolean {
  // A save of the text keeps the block, so a post without it is not what was asked for.
  const asked: PostState = { ...(request.asked ?? sent), isBlocked: known.isBlocked && !endsBlock && !request.asked }
  if (isSamePublication(now, asked) && now.visibility === asked.visibility) return true
  // The dialogs of the other buttons show the visibility the post is published with.
  const isPlain = !request.asked && (!request.action || request.action === 'draft') && sent.draft === known.draft && isSameTime(sent.publishAt || null, known.publishAt || null)
  return isPlain && isSamePublication(now, known) && (choseVisibility || !isMoreVisible(now, known))
}

function isPublic(state: PostState): boolean {
  return readership(state) === EVERYBODY
}

export type Refusal = 'publishedMeanwhile' | 'publishedNotScheduled' | 'publishedNotRenamed' |
  'changedMeanwhile' | 'notPublishedMeanwhile' | 'notScheduledMeanwhile' | 'notRenamedMeanwhile' | 'changesNotSaved'

/** Why a request changed nothing when the post had changed from `known` to `now`, by the keys of the sentences to show. */
export function refusal(request: SaveRequest, known: PostState | null, now: PostState | null, savesItself: boolean, isUnsaved: boolean): Refusal[] {
  const pressed = request.renameTo !== undefined ? 'rename' : request.asked?.action ?? request.action
  const isPublicNow = known !== null && now !== null && !isPublic(known) && isPublic(now)
  const isArticle = isPublicNow && !savesItself
  let changed: Refusal
  if (pressed === 'schedule') changed = isArticle ? 'publishedNotScheduled' : 'notScheduledMeanwhile'
  else if (pressed === 'rename') changed = isArticle ? 'publishedNotRenamed' : 'notRenamedMeanwhile'
  else if (isArticle) changed = 'publishedMeanwhile'
  else changed = pressed === 'publish' && !isPublicNow ? 'notPublishedMeanwhile' : 'changedMeanwhile'
  return isUnsaved ? [changed, 'changesNotSaved'] : [changed]
}
