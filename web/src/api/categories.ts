// Category API calls.
import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import {
  CategoryInfo as CategoryInfoSchema,
  CategoryDeleteResponse as CategoryDeleteResponseSchema,
} from './generated'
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
): Promise<{ deleted: string; moved_to_target: number; moved_to_general: number }> {
  return request(`/spaces/${e(space)}/categories/${e(slug)}`, {
    method: 'DELETE',
    body: JSON.stringify(payload ?? {}),
  }, CategoryDeleteResponseSchema)
}
