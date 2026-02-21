import type {
  SubblogInfo, CreateSubblog,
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

// --- Subblogs ---

export function listSubblogs(): Promise<SubblogInfo[]> {
  return request('/subblogs')
}

export function getSubblog(slug: string): Promise<SubblogInfo> {
  return request(`/subblogs/${slug}`)
}

export function createSubblog(data: CreateSubblog): Promise<SubblogInfo> {
  return request('/subblogs', {
    method: 'POST',
    body: JSON.stringify(data),
  })
}

// --- Categories ---

export function listCategories(subblog: string): Promise<CategoryInfo[]> {
  return request(`/subblogs/${subblog}/categories`)
}

export function createCategory(
  subblog: string,
  data: CreateCategory,
): Promise<CategoryInfo> {
  return request(`/subblogs/${subblog}/categories`, {
    method: 'POST',
    body: JSON.stringify(data),
  })
}

// --- Posts ---

export function listAllPosts(): Promise<PostEntry[]> {
  return request('/posts')
}

export function listPosts(
  subblog: string,
  category: string,
): Promise<PostInfo[]> {
  return request(`/subblogs/${subblog}/${category}/posts`)
}

export function getPost(
  subblog: string,
  category: string,
  slug: string,
): Promise<PostFull> {
  return request(`/subblogs/${subblog}/${category}/posts/${slug}`)
}

export function createPost(
  subblog: string,
  category: string,
  data: CreatePost,
): Promise<PostInfo> {
  return request(`/subblogs/${subblog}/${category}/posts`, {
    method: 'POST',
    body: JSON.stringify(data),
  })
}

export function updatePost(
  subblog: string,
  category: string,
  slug: string,
  data: UpdatePost,
): Promise<PostInfo> {
  return request(`/subblogs/${subblog}/${category}/posts/${slug}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  })
}

export function deletePost(
  subblog: string,
  category: string,
  slug: string,
): Promise<{ deleted: string }> {
  return request(`/subblogs/${subblog}/${category}/posts/${slug}`, {
    method: 'DELETE',
  })
}

// --- Media ---

export function listMedia(): Promise<MediaEntry[]> {
  return request('/media')
}

export async function uploadMedia(
  subblog: string,
  category: string,
  files: FileList,
): Promise<MediaEntry[]> {
  const formData = new FormData()
  for (const file of files) {
    formData.append('files', file)
  }

  const res = await fetch(`${API_BASE}/media/${subblog}/${category}`, {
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
  subblog: string,
  category: string,
  filename: string,
): Promise<{ deleted: string }> {
  return request(`/media/${subblog}/${category}/${filename}`, {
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
