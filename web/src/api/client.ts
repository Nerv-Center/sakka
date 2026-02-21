import type {
  SpaceInfo, CreateSpace, UpdateSpace,
  CategoryInfo, CreateCategory,
  PostEntry, PostInfo, PostFull, CreatePost, UpdatePost,
  MediaEntry,
  SettingsResponse, UpdateSettings,
  PreviewRequest, PreviewResult,
  ApiError,
} from './types'

const API_BASE = '/api'

function getAuthHeaders(): Record<string, string> {
  const token = localStorage.getItem('sakka_token')
  if (token) {
    return { Authorization: `Bearer ${token}` }
  }
  return {}
}

async function request<T>(
  path: string,
  options: RequestInit = {},
): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      ...getAuthHeaders(),
      ...options.headers,
    },
  })

  if (!res.ok) {
    const body: ApiError = await res.json().catch(() => ({
      error: `HTTP ${res.status}`,
    }))
    throw new Error(body.error)
  }

  return res.json() as Promise<T>
}

// --- Spaces ---

export function listSpaces(): Promise<SpaceInfo[]> {
  return request('/spaces')
}

export function getSpace(slug: string): Promise<SpaceInfo> {
  return request(`/spaces/${slug}`)
}

export function createSpace(data: CreateSpace): Promise<SpaceInfo> {
  return request('/spaces', {
    method: 'POST',
    body: JSON.stringify(data),
  })
}

export function updateSpace(slug: string, data: UpdateSpace): Promise<SpaceInfo> {
  return request(`/spaces/${slug}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  })
}

// --- Categories ---

export function listCategories(space: string): Promise<CategoryInfo[]> {
  return request(`/spaces/${space}/categories`)
}

export function createCategory(
  space: string,
  data: CreateCategory,
): Promise<CategoryInfo> {
  return request(`/spaces/${space}/categories`, {
    method: 'POST',
    body: JSON.stringify(data),
  })
}

// --- Posts ---

export function listAllPosts(): Promise<PostEntry[]> {
  return request('/posts')
}

export function listPosts(
  space: string,
  category: string,
): Promise<PostInfo[]> {
  return request(`/spaces/${space}/${category}/posts`)
}

export function getPost(
  space: string,
  category: string,
  slug: string,
): Promise<PostFull> {
  return request(`/spaces/${space}/${category}/posts/${slug}`)
}

export function createPost(
  space: string,
  category: string,
  data: CreatePost,
): Promise<PostInfo> {
  return request(`/spaces/${space}/${category}/posts`, {
    method: 'POST',
    body: JSON.stringify(data),
  })
}

export function updatePost(
  space: string,
  category: string,
  slug: string,
  data: UpdatePost,
): Promise<PostInfo> {
  return request(`/spaces/${space}/${category}/posts/${slug}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  })
}

export function deletePost(
  space: string,
  category: string,
  slug: string,
): Promise<{ deleted: string }> {
  return request(`/spaces/${space}/${category}/posts/${slug}`, {
    method: 'DELETE',
  })
}

// --- Media ---

export function listMedia(): Promise<MediaEntry[]> {
  return request('/media')
}

export async function uploadMedia(
  space: string,
  category: string,
  files: FileList,
): Promise<MediaEntry[]> {
  const formData = new FormData()
  for (const file of files) {
    formData.append('files', file)
  }

  const res = await fetch(`${API_BASE}/media/${space}/${category}`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: formData,
  })

  if (!res.ok) {
    const body: ApiError = await res.json().catch(() => ({
      error: `HTTP ${res.status}`,
    }))
    throw new Error(body.error)
  }

  return res.json() as Promise<MediaEntry[]>
}

export function deleteMedia(
  space: string,
  category: string,
  filename: string,
): Promise<{ deleted: string }> {
  return request(`/media/${space}/${category}/${filename}`, {
    method: 'DELETE',
  })
}

// --- Settings ---

export function getSettings(): Promise<SettingsResponse> {
  return request('/settings')
}

export function updateSettings(data: UpdateSettings): Promise<SettingsResponse> {
  return request('/settings', {
    method: 'PUT',
    body: JSON.stringify(data),
  })
}

// --- Build / Preview ---

export function triggerBuild(): Promise<{ status: string }> {
  return request('/build', { method: 'POST' })
}

export function preview(data: PreviewRequest): Promise<PreviewResult> {
  return request('/preview', {
    method: 'POST',
    body: JSON.stringify(data),
  })
}
