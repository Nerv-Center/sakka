// Mirrors the Rust API structs in engine/src/api/

// --- Subblogs ---

export interface SubblogInfo {
  slug: string
  name: string
  description: string | null
  theme: string | null
}

export interface CreateSubblog {
  name: string
  description?: string
  theme?: string
}

// --- Categories ---

export interface CategoryInfo {
  slug: string
  name: string
  description: string | null
}

export interface CreateCategory {
  name: string
  description?: string
}

// --- Posts ---

export interface PostInfo {
  slug: string
  title: string
  date: string
  tags: string[]
  summary: string | null
  draft: boolean
}

export interface PostEntry extends PostInfo {
  subblog: string
  category: string
}

export interface PostFull extends PostInfo {
  body: string
}

export interface CreatePost {
  title: string
  tags?: string[]
  summary?: string
  draft?: boolean
  body: string
}

export interface UpdatePost {
  title?: string
  tags?: string[]
  summary?: string
  draft?: boolean
  body?: string
}

// --- Build / Preview ---

export interface PreviewRequest {
  body: string
}

export interface PreviewResult {
  html: string
}

// --- Error ---

export interface ApiError {
  error: string
}
