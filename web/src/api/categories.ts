// Category API calls.
import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import {
  CategoryInfo as CategoryInfoSchema,
  CategoryDeleteResponse as CategoryDeleteResponseSchema,
  CategoryDeletion as CategoryDeletionSchema,
  CategoryDeletionStarted as CategoryDeletionStartedSchema,
} from './generated'
import type { CategoryDeleteResponse, CategoryDeletion, CategoryDeletionStarted } from './generated'
import type { CategoryInfo, CreateCategory, UpdateCategory } from './types'

const e = encodeURIComponent

// --- Categories ---

export function listCategories(space: string): Promise<CategoryInfo[]> {
  return request(`/spaces/${e(space)}/categories`, {}, Type.Array(CategoryInfoSchema))
}

export function createCategory(
  space: string,
  data: CreateCategory,
): Promise<CategoryInfo> {
  return request(`/spaces/${e(space)}/categories`, {
    method: 'POST',
    body: JSON.stringify(data),
  }, CategoryInfoSchema)
}

export function updateCategory(
  space: string,
  slug: string,
  data: UpdateCategory,
): Promise<CategoryInfo> {
  return request(`/spaces/${e(space)}/categories/${e(slug)}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, CategoryInfoSchema)
}

export function deleteCategory(
  space: string,
  slug: string,
  payload?: {
    selected_posts?: string[]
    target_space?: string
    target_category?: string
  },
): Promise<CategoryDeleteResponse | CategoryDeletionStarted> {
  return request(`/spaces/${e(space)}/categories/${e(slug)}`, {
    method: 'DELETE',
    body: JSON.stringify(payload ?? {}),
  }, Type.Union([CategoryDeleteResponseSchema, CategoryDeletionStartedSchema]))
}

export function listCategoryDeletions(space: string): Promise<CategoryDeletion[]> {
  return request(`/spaces/${e(space)}/category-deletions`, {}, Type.Array(CategoryDeletionSchema))
}

function deletionAction(space: string, slug: string, action: 'stop' | 'resume' | 'keep'): Promise<CategoryDeletion> {
  return request(`/spaces/${e(space)}/categories/${e(slug)}/deletion/${action}`, { method: 'POST' }, CategoryDeletionSchema)
}

export const stopCategoryDeletion = (space: string, slug: string) => deletionAction(space, slug, 'stop')
export const resumeCategoryDeletion = (space: string, slug: string) => deletionAction(space, slug, 'resume')
export const keepCategory = (space: string, slug: string) => deletionAction(space, slug, 'keep')

/** The categories a post can be put in: those being deleted are left out, except `keep`. */
export function destinationCategories(categories: CategoryInfo[], keep?: string): CategoryInfo[] {
  return categories.filter(c => !c.deleting || c.slug === keep)
}
