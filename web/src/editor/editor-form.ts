import type { Ref } from 'vue'

/** Editable fields shared by saving, dirty tracking and local recovery. */
export interface EditorForm {
  title: string
  body: string
  tags: string[]
  summary: string
  byline: string
  draft: boolean
  date: string
  publishAt: string | null
  visibility: string
  sticky: boolean
  parentCategory: string | null
  parentSlug: string | null
  license: string | null
  cover: string | null
  customSlug: string
  slugEditing: boolean
  slugManuallyEdited: boolean
  versionNote: string
}
export type EditorFormRefs = { [K in keyof EditorForm]: Ref<EditorForm[K]> }
export function readEditorForm(fields: EditorFormRefs): EditorForm {
  return {
    title: fields.title.value, body: fields.body.value, tags: [...fields.tags.value],
    summary: fields.summary.value, byline: fields.byline.value, draft: fields.draft.value, date: fields.date.value,
    publishAt: fields.publishAt.value, visibility: fields.visibility.value,
    sticky: fields.sticky.value, parentCategory: fields.parentCategory.value,
    parentSlug: fields.parentSlug.value, license: fields.license.value, cover: fields.cover.value,
    customSlug: fields.customSlug.value, slugEditing: fields.slugEditing.value,
    slugManuallyEdited: fields.slugManuallyEdited.value, versionNote: fields.versionNote.value,
  }
}
/** The form as a save stores it. An open rename field of an existing post belongs to no save: the rename has a request of its own. */
export function storedForm(form: EditorForm, isEditing: boolean): EditorForm {
  return isEditing ? { ...form, customSlug: '', slugEditing: false } : form
}
export function applyEditorForm(fields: EditorFormRefs, data: Partial<EditorForm>) {
  function apply<K extends keyof EditorForm>(key: K) {
    const value = data[key]
    if (value !== undefined) fields[key].value = Array.isArray(value) ? [...value] as EditorForm[K] : value
  }
  for (const key of Object.keys(readEditorForm(fields)) as (keyof EditorForm)[]) apply(key)
}
