// --- Themes ---

export interface ThemeInfo {
  slug: string
  templates: string[]
}

export interface CreateTheme {
  name: string
  from?: string
  theme_type?: 'homepage' | 'content' | 'full'
}

export interface ThemeFile {
  path: string
  kind: 'template' | 'static'
}

export interface ThemeFileContent {
  path: string
  content: string
}

// --- Theme Fonts ---

export interface FontFile {
  filename: string
  format: string
  weight: string
  style: string
  size: number
}

export interface FontFamily {
  family: string
  files: FontFile[]
}
