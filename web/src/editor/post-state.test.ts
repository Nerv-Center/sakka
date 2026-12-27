import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { EditorForm } from './editor-form'
import { dueTime, isSamePublication, mayRepeatAutomatically, maySendAgain, refusal, prepare, type PostState, type SaveRequest } from './post-state'

const NOW = '2026-12-01T12:00:00Z', passed = '2026-11-01T09:30:20Z', later = '2099-01-01T09:30:20Z', other = '2099-02-02T09:30:00Z'
beforeEach(() => { vi.useFakeTimers({ now: new Date(NOW) }) })
afterEach(() => { vi.useRealTimers() })

const post = (fields: Partial<PostState> = {}): PostState => ({ draft: false, publishAt: null, visibility: 'public', isBlocked: false, ...fields })
const form = (fields: Partial<EditorForm>): EditorForm => ({
  title: 'Due', body: 'Text', tags: ['a'], summary: '', byline: '', draft: false, date: '2026-10-27', publishAt: null, visibility: 'public', sticky: false,
  parentCategory: null, parentSlug: null, license: null, cover: null, customSlug: '', slugEditing: false, slugManuallyEdited: false, versionNote: '', ...fields,
})
const draft = post({ draft: true }), scheduled = post({ publishAt: later }), blocked = post({ publishAt: later, isBlocked: true })

it.each<[string, PostState, string | null]>([
  ['no time', post(), null], ['an empty time', post({ publishAt: '' }), null], ['a time to come', scheduled, later], ['a time that has passed', post({ publishAt: passed }), null],
  ['a passed time that is blocked', post({ publishAt: passed, isBlocked: true }), passed], ['a passed time of a draft', post({ publishAt: passed, draft: true }), passed],
])('with %s a post is due at the time that decides about it', (_, state, expected) => {
  expect(dueTime(state)).toBe(expected)
})

it('is the same publication when the time has passed or is gone, but not with another draft state, time or block', () => {
  expect(isSamePublication(post({ publishAt: passed }), post())).toBe(true)
  for (const state of [draft, scheduled, blocked]) expect(isSamePublication(state, post())).toBe(false)
  expect(isSamePublication(scheduled, blocked)).toBe(false)
  expect(isSamePublication(scheduled, post({ publishAt: other }))).toBe(false)
})

type Sent = [draft: boolean, publishAt: string | null, endsBlock: boolean]
it.each<[string, Partial<EditorForm>, SaveRequest, string | null, boolean, Sent]>([
  ['the text of an article', {}, {}, null, false, [false, null, false]],
  ['the text of a scheduled post', { publishAt: later }, {}, null, false, [false, later, false]],
  ['a draft, whose time goes', { draft: true, publishAt: later }, { action: 'draft' }, null, false, [true, null, false]],
  ['the text of a draft', { draft: true, publishAt: later }, {}, null, false, [true, later, false]],
  ['Publish', { draft: true, publishAt: later }, { action: 'publish' }, null, false, [false, null, false]],
  ['Schedule', { draft: true, publishAt: later }, { action: 'schedule' }, null, false, [false, later, false]],
  ['a time in the minute it has', { publishAt: later }, { action: 'schedule', newTime: '2099-01-01T09:30:00.000Z' }, null, false, [false, later, false]],
  ['another time', { publishAt: later }, { action: 'schedule', newTime: other }, null, false, [false, other, false]],
  ['the text of a blocked post', { publishAt: '2026-11-01T09:30:00Z' }, {}, passed, false, [false, passed, false]],
  ['a blocked post for a new time', { publishAt: later }, {}, passed, false, [false, later, true]],
  ['the blocked time again', { publishAt: passed }, { action: 'schedule', newTime: passed }, passed, false, [false, passed, true]],
  ['a blocked post at once', { publishAt: passed }, { action: 'publish' }, passed, false, [false, null, true]],
  ['a blocked draft as a draft', { draft: true, publishAt: passed }, { action: 'draft' }, passed, false, [true, passed, false]],
  ['a blocked post without its time', { publishAt: null }, {}, passed, false, [false, null, true]],
  ['the blocked post of another author without its time', { publishAt: null }, {}, passed, true, [false, passed, false]],
  ['the blocked post of another author as a draft', { publishAt: later }, { action: 'draft' }, passed, true, [true, passed, false]],
])('sends %s', (_, fields, request, blockedTime, limited, expected) => {
  const before = form(fields)
  const { before: kept, sent, endsBlock } = prepare(before, request, blockedTime, limited)
  expect([sent.draft, sent.publishAt, endsBlock]).toEqual(expected)
  expect([kept, sent.tags]).toEqual([form(fields), ['a']])
  expect(sent.tags).not.toBe(before.tags)
})

it('compares times as points in time', () => {
  for (const same of ['2099-01-01T09:30:20.000Z', '2099-01-01T10:30:20+01:00']) expect(isSamePublication(scheduled, post({ publishAt: same }))).toBe(true)
  expect(isSamePublication(scheduled, post({ publishAt: '2099-01-01T09:30:00Z' }))).toBe(false)
  expect([isSamePublication(post({ publishAt: 'soon' }), post({ publishAt: 'later' })), isSamePublication(post({ publishAt: 'soon' }), post({ publishAt: 'soon' }))]).toEqual([false, true])
})

const save: SaveRequest = {}
const blockedDraft = post({ draft: true, publishAt: passed, isBlocked: true })
type Case = [string, SaveRequest, Partial<PostState>, PostState, PostState, boolean, endsBlock?: boolean, choseVisibility?: boolean]
it.each<Case>([
  ['Save on a blocked post that somebody published', save, { publishAt: passed }, post({ publishAt: passed, isBlocked: true }), post(), false],
  ['Save with a new time for a blocked post that has it by now', save, { publishAt: later }, post({ publishAt: passed, isBlocked: true }), scheduled, true, true],
  ['Publish now on a blocked post that is published by now', { action: 'publish' }, {}, blocked, post(), true, true],
  ['the text before Publish now on a blocked post that is published by now', { asked: { ...post(), action: 'publish' } }, { publishAt: passed }, post({ publishAt: passed, isBlocked: true }), post(), true],
  ...(['private', 'unlisted', 'public'] as const).flatMap((visibility, i, all) => all.map((before, j): Case => [
    `Save on a post that went from ${before} to ${visibility}`, save, { visibility: before }, post({ visibility: before }), post({ visibility }), i <= j,
  ])),
  ['Save on a scheduled post that more people may read by now', save, { publishAt: later, visibility: 'private' }, { ...scheduled, visibility: 'private' }, scheduled, false],
  ['Save draft on a draft that more people may read by now', { action: 'draft' }, { draft: true, visibility: 'private' }, { ...draft, visibility: 'private' }, draft, true],
  ['Save on a blocked draft that more people may read by now', save, { draft: true, publishAt: passed, visibility: 'private' }, { ...blockedDraft, visibility: 'private' }, blockedDraft, false],
  ['Save with another visibility on a post that more people may read by now', save, { visibility: 'unlisted' }, post({ visibility: 'private' }), post(), true, false, true],
  ['Save after only the visibility became narrower', save, {}, post(), post({ visibility: 'private' }), true],
  ['Schedule on a post that fewer people may read by now', { action: 'schedule', newTime: later }, { publishAt: later }, scheduled, { ...scheduled, visibility: 'private' }, false],
  ['the text before Publish now on a draft that fewer people may read by now', { asked: { ...post(), action: 'publish' } }, { draft: true }, draft, { ...draft, visibility: 'private' }, false],
  ['Save after the time passed as planned', save, { publishAt: passed }, post({ publishAt: passed }), post(), true],
  ['Save draft after somebody published the draft', { action: 'draft' }, draft, draft, post(), false],
  ['Save after somebody made the post a draft', save, {}, post(), draft, false],
  ['Save after somebody gave another time', save, { publishAt: later }, scheduled, post({ publishAt: other }), false],
  ['Save after the schedule was blocked', save, { publishAt: later }, scheduled, blocked, false],
  ['Save with the time of the post in another format', save, { publishAt: '2099-01-01T09:30:20.000Z' }, scheduled, post({ publishAt: later, visibility: 'private' }), true],
  ['Save on a blocked post that is published by now, before its time', save, { publishAt: later }, blocked, post(), false],
  ['Save on a blocked draft that is published by now', save, { draft: true, publishAt: passed }, blockedDraft, post(), false],
  ['Save on a blocked draft that is scheduled again by now', save, { draft: true, publishAt: passed }, blockedDraft, scheduled, false],
  ['Save on a blocked post that more people may read by now', save, { publishAt: later, visibility: 'private' }, { ...blocked, visibility: 'private' }, blocked, false],
  ['Save on a private post that is public since its time', save, { publishAt: passed, visibility: 'private' }, post({ publishAt: passed, visibility: 'private' }), post(), false],
  ['Save with a new time for a blocked post that has another time by now', save, { publishAt: later }, post({ publishAt: passed, isBlocked: true }), post({ publishAt: other }), false, true],
  ['Save with a new time for a post that is still blocked', save, { publishAt: later }, post({ publishAt: passed, isBlocked: true }), post({ publishAt: passed, isBlocked: true, visibility: 'private' }), false, true],
  ['Save draft on a post that is a draft by now', { action: 'draft' }, { draft: true }, post(), draft, true],
  ['the text before Schedule on a post that has that time by now', { asked: { ...scheduled, action: 'schedule' } }, { publishAt: other }, post({ publishAt: other }), scheduled, true],
  ['Publish on a post that is published by now', { action: 'publish' }, {}, draft, post(), true],
  ['Publish on a post with another visibility by now', { action: 'publish' }, { visibility: 'private' }, post({ draft: true, visibility: 'private' }), draft, false],
])('decides about %s', (_, request, sent, known, now, expected, endsBlock = false, choseVisibility = false) => {
  expect(maySendAgain(request, { sent: post(sent), endsBlock }, known, now, choseVisibility)).toBe(expected)
})

const unlisted = post({ visibility: 'unlisted' }), hidden = post({ visibility: 'private' }), hiddenDraft = post({ draft: true, visibility: 'private' })
const publish: SaveRequest = { action: 'publish' }, schedule: SaveRequest = { action: 'schedule' }, rename: SaveRequest = { renameTo: 'due-soon' }
const textBeforePublish: SaveRequest = { asked: { ...post(), action: 'publish' } }, textBeforeSchedule: SaveRequest = { asked: { ...scheduled, action: 'schedule' } }
describe.each([[false, []], [true, ['changesNotSaved']]])('a refused request, with unsaved changes: %s,', (isUnsaved, unsaved) => {
  const wasHidden = [['a draft', draft], ['a private draft', hiddenDraft], ['a scheduled post', scheduled], ['a blocked post', blocked], ['an unlisted post', unlisted], ['a private post', hidden], ['a private post whose time has passed', post({ publishAt: passed, visibility: 'private' })]] as const
  it.each<[string, SaveRequest, string, string]>([
    ['Save', save, 'publishedMeanwhile', 'changedMeanwhile'],
    ['Save draft', { action: 'draft' }, 'publishedMeanwhile', 'changedMeanwhile'],
    ['Publish', publish, 'publishedMeanwhile', 'changedMeanwhile'],
    ['the text before Publish now', textBeforePublish, 'publishedMeanwhile', 'changedMeanwhile'],
    ['Schedule', schedule, 'publishedNotScheduled', 'notScheduledMeanwhile'],
    ['the text before Schedule', textBeforeSchedule, 'publishedNotScheduled', 'notScheduledMeanwhile'],
    ['a new slug', rename, 'publishedNotRenamed', 'notRenamedMeanwhile'],
    ['a new slug of a draft', { ...rename, action: 'draft' }, 'publishedNotRenamed', 'notRenamedMeanwhile'],
  ])('names %s on a post that is public now', (_, request, article, page) => {
    for (const [name, known] of wasHidden) {
      expect([name, refusal(request, known, post(), false, isUnsaved), refusal(request, known, post(), true, isUnsaved)]).toEqual([name, [article, ...unsaved], [page, ...unsaved]])
    }
  })

  it.each<[string, SaveRequest, string]>([
    ['Save', save, 'changedMeanwhile'], ['Save draft', { action: 'draft' }, 'changedMeanwhile'],
    ['Publish', publish, 'notPublishedMeanwhile'], ['the text before Publish now', textBeforePublish, 'notPublishedMeanwhile'],
    ['Schedule', schedule, 'notScheduledMeanwhile'], ['the text before Schedule', textBeforeSchedule, 'notScheduledMeanwhile'],
    ['a new slug', rename, 'notRenamedMeanwhile'],
  ])('names %s after any other change', (_, request, expected) => {
    const changes: Array<[string, PostState | null, PostState | null]> = [
      ['draft to unlisted', draft, unlisted], ['draft to scheduled', draft, scheduled], ['private to unlisted', hidden, unlisted],
      ['private to scheduled', hidden, scheduled], ['scheduled to blocked', scheduled, blocked], ['public to draft', post(), draft], ['not read again', null, null],
    ]
    for (const [name, known, now] of changes) {
      for (const savesItself of [false, true]) expect([name, refusal(request, known, now, savesItself, isUnsaved)]).toEqual([name, [expected, ...unsaved]])
    }
  })
})

type Repeat = [string, first: PostState, next: PostState, boolean, asked?: PostState]
it.each<Repeat>([
  ['a public post that is a draft by now', post(), draft, true], ['a public post that is private by now', post(), hidden, true],
  ['a post published at its time', post({ publishAt: passed }), post(), true], ['a draft that got a time', draft, scheduled, false],
  ['a private post that is public from its time by now', post({ publishAt: later, visibility: 'private' }), scheduled, false], ['a draft that got a time as private', draft, post({ publishAt: later, visibility: 'private' }), true],
  ['a blocked post that got a new time', blocked, post({ publishAt: other }), false], ['a scheduled post that got a later time', scheduled, post({ publishAt: other }), true],
  ['a scheduled post that got an earlier time', post({ publishAt: other }), scheduled, false], ['a scheduled post that is private from an earlier time', post({ publishAt: other }), post({ publishAt: later, visibility: 'private' }), true],
  ['a scheduled post whose time could not be read', post({ publishAt: 'soon' }), scheduled, false], ['a private draft that is a public one by now', hiddenDraft, draft, true],
  ['a blocked private draft that is a blocked public one by now', { ...blockedDraft, visibility: 'private' }, blockedDraft, false],
  ['a blocked private post that is a blocked public one by now', { ...blocked, visibility: 'private' }, blocked, false], ['a public post that got a time', post(), scheduled, true],
  ['a draft that is published by now', draft, post(), false], ['a draft that is published as private by now', { ...draft, visibility: 'private' }, hidden, true],
  ['a scheduled post that is published before its time', scheduled, post(), false], ['a blocked post that is published by now', post({ publishAt: passed, isBlocked: true }), post(), false],
  ['a private post that is unlisted by now', hidden, unlisted, false], ['an unlisted post that is public by now', unlisted, post(), false],
  ['a draft that a lost Publish now made public', draft, post(), true, post()], ['a draft that somebody made public after a lost Publish now as unlisted', { ...draft, visibility: 'unlisted' }, post(), false, unlisted],
])('repeats the automatic save of %s only for no more readers', (_, first, next, expected, asked) => {
  expect(mayRepeatAutomatically({ sent: first, endsBlock: false }, first, { sent: next, endsBlock: false }, next, asked ?? null)).toBe(expected)
})
