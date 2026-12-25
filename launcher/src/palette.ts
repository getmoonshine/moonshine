import type { BackendPresetId, PresetId, Theme, Values } from './types'

export interface ThemeTokenMeta {
  key: string
  label: string
  group: 'core' | 'detail'
}

export interface PalettePreset {
  id: PresetId
  backendPreset: BackendPresetId
  name: string
  tagline: string
  scheme: 'dark' | 'light'
  tokens: Record<string, string>
}

export const THEME_TOKENS: ThemeTokenMeta[] = [
  { key: 'bg', label: 'Base', group: 'core' },
  { key: 'surface', label: 'Surface', group: 'core' },
  { key: 'fg', label: 'Text', group: 'core' },
  { key: 'accent', label: 'Accent', group: 'core' },
  { key: 'bg-elevated', label: 'Panel', group: 'detail' },
  { key: 'surface-hover', label: 'Surface Hover', group: 'detail' },
  { key: 'border', label: 'Hairline', group: 'detail' },
  { key: 'border-strong', label: 'Strong Border', group: 'detail' },
  { key: 'fg-muted', label: 'Muted Text', group: 'detail' },
  { key: 'fg-subtle', label: 'Subtle Text', group: 'detail' },
  { key: 'accent-fg', label: 'Accent Text', group: 'detail' },
  { key: 'ok', label: 'Ready / OK', group: 'detail' },
  { key: 'warn', label: 'Caution', group: 'detail' },
  { key: 'danger', label: 'Error', group: 'detail' },
]

export const CORE_TOKEN_KEYS = ['bg', 'surface', 'fg', 'accent'] as const

export const PALETTE_PRESETS: PalettePreset[] = [
  {
    id: 'ember',
    backendPreset: 'ember',
    name: 'Black',
    tagline: 'White on black',
    scheme: 'dark',
    tokens: {
      bg: '#000000',
      'bg-elevated': '#0e0e0e',
      surface: '#1b1b1b',
      'surface-hover': '#292929',
      border: '#2a2a2a',
      'border-strong': '#646464',
      fg: '#ffffff',
      'fg-muted': '#b8b8b8',
      'fg-subtle': '#8f8f8f',
      accent: '#ffffff',
      'accent-fg': '#000000',
      ok: '#ffffff',
      warn: '#d0d0d0',
      danger: '#ff6b5e',
    },
  },
  {
    id: 'paper',
    backendPreset: 'paper',
    name: 'White',
    tagline: 'Black on white',
    scheme: 'light',
    tokens: {
      bg: '#ffffff',
      'bg-elevated': '#f3f3f3',
      surface: '#e6e6e6',
      'surface-hover': '#d8d8d8',
      border: '#d6d6d6',
      'border-strong': '#808080',
      fg: '#000000',
      'fg-muted': '#444444',
      'fg-subtle': '#636363',
      accent: '#000000',
      'accent-fg': '#ffffff',
      ok: '#000000',
      warn: '#444444',
      danger: '#b3261e',
    },
  },
]

// Preserve saved palettes and their overrides without offering them in either picker.
const LEGACY_PRESETS: PalettePreset[] = [
  {
    id: 'obsidian',
    backendPreset: 'obsidian',
    name: 'New Moon',
    tagline: 'Near black, no color',
    scheme: 'dark',
    tokens: {
      bg: '#08090b',
      'bg-elevated': '#0f1114',
      surface: '#171a1e',
      'surface-hover': '#21252b',
      border: '#24282e',
      'border-strong': '#4a515b',
      fg: '#f1f2f0',
      'fg-muted': '#a6acb2',
      'fg-subtle': '#7a8189',
      accent: '#d9dee2',
      'accent-fg': '#0c0e10',
      ok: '#8fc3b4',
      warn: '#d9a566',
      danger: '#e07b70',
    },
  },
  {
    id: 'vice',
    backendPreset: 'vice',
    name: 'Blackberry',
    tagline: 'Dark fruit and violet',
    scheme: 'dark',
    tokens: {
      bg: '#130d18',
      'bg-elevated': '#1c1323',
      surface: '#291c33',
      'surface-hover': '#362644',
      border: '#38284a',
      'border-strong': '#6b4d86',
      fg: '#f7f0f7',
      'fg-muted': '#c0aecb',
      'fg-subtle': '#927ea1',
      accent: '#d7a3f0',
      'accent-fg': '#1b0a26',
      ok: '#8fd6c4',
      warn: '#f0ad66',
      danger: '#f27a8c',
    },
  },
  {
    id: 'ocean',
    backendPreset: 'ocean',
    name: 'Blue Moon',
    tagline: 'Cold blue night',
    scheme: 'dark',
    tokens: {
      bg: '#081120',
      'bg-elevated': '#0e1a2e',
      surface: '#15263f',
      'surface-hover': '#1d3354',
      border: '#203655',
      'border-strong': '#41658f',
      fg: '#edf3fb',
      'fg-muted': '#a3b8d2',
      'fg-subtle': '#7690b0',
      accent: '#8fc1ff',
      'accent-fg': '#06152b',
      ok: '#7fdcc6',
      warn: '#f0b06a',
      danger: '#ff8078',
    },
  },
  {
    id: 'leonida',
    backendPreset: 'leonida',
    name: 'Apple Pie',
    tagline: 'Warm copper and spice',
    scheme: 'dark',
    tokens: {
      bg: '#160e08',
      'bg-elevated': '#21150d',
      surface: '#302016',
      'surface-hover': '#402c1f',
      border: '#432e20',
      'border-strong': '#7d5a40',
      fg: '#f9f0e4',
      'fg-muted': '#ccb49b',
      'fg-subtle': '#a08872',
      accent: '#f0a55a',
      'accent-fg': '#201004',
      ok: '#a3cf9a',
      warn: '#f2cc62',
      danger: '#ee6c84',
    },
  },
  {
    id: 'zinc',
    backendPreset: 'zinc',
    name: 'Zinc',
    tagline: 'Cool neutral dark',
    scheme: 'dark',
    tokens: {
      bg: '#18181b',
      'bg-elevated': '#1f1f23',
      surface: '#27272c',
      'surface-hover': '#313138',
      border: '#32323a',
      'border-strong': '#4d4d59',
      fg: '#f4f4f6',
      'fg-muted': '#a1a1aa',
      'fg-subtle': '#71717a',
      accent: '#f4f4f6',
      'accent-fg': '#18181b',
      ok: '#7ea68d',
      warn: '#c2a46e',
      danger: '#c67d81',
    },
  },
  {
    id: 'chalk',
    backendPreset: 'chalk',
    name: 'Chalk',
    tagline: 'Crisp studio gray',
    scheme: 'light',
    tokens: {
      bg: '#e6e6e4',
      'bg-elevated': '#f0f0ee',
      surface: '#dcdcd9',
      'surface-hover': '#d0d0cc',
      border: '#c4c4c0',
      'border-strong': '#92928d',
      fg: '#171717',
      'fg-muted': '#4a4a48',
      'fg-subtle': '#72726f',
      accent: '#1a1a1a',
      'accent-fg': '#f5f5f3',
      ok: '#386144',
      warn: '#755318',
      danger: '#8c3838',
    },
  },
  {
    id: 'ink',
    backendPreset: 'obsidian',
    name: 'Ink',
    tagline: 'Pure high-contrast B&W',
    scheme: 'dark',
    tokens: {
      bg: '#000000',
      'bg-elevated': '#080808',
      surface: '#111111',
      'surface-hover': '#1d1d1d',
      border: '#2c2c2c',
      'border-strong': '#686868',
      fg: '#ffffff',
      'fg-muted': '#c2c2c2',
      'fg-subtle': '#808080',
      accent: '#ffffff',
      'accent-fg': '#000000',
      ok: '#ffffff',
      warn: '#b8b8b8',
      danger: '#ffffff',
    },
  },
]

const ALL_PRESETS = [...PALETTE_PRESETS, ...LEGACY_PRESETS]
const HEX_RE = /^#[\da-f]{6}$/i

export function isValidHex(value: string): boolean {
  return HEX_RE.test(value.trim())
}

export function normalizeHex(value: string): string {
  return value.trim().toLowerCase()
}

export function getPreset(id: PresetId): PalettePreset {
  return ALL_PRESETS.find(preset => preset.id === id) ?? PALETTE_PRESETS[0]
}

const INK_PRESET = getPreset('ink')

function matchesPresetColors(colors: Values, preset: PalettePreset): boolean {
  return THEME_TOKENS.every(({ key }) => {
    const actual = colors[key]
    return typeof actual === 'string' && actual.toLowerCase() === preset.tokens[key].toLowerCase()
  })
}

export function detectActivePreset(theme: Theme): PresetId {
  if (theme.preset === 'obsidian' && matchesPresetColors(theme.colors, INK_PRESET)) {
    return 'ink'
  }
  const found = ALL_PRESETS.find(
    preset => preset.id !== 'ink' && preset.backendPreset === theme.preset,
  )
  return found ? found.id : 'ember'
}

export function hasCustomTokenOverrides(theme: Theme): boolean {
  const active = detectActivePreset(theme)
  if (active === 'ink') return false
  return Object.keys(theme.colors).length > 0
}

export function buildThemeForPreset(id: PresetId): Theme {
  const preset = getPreset(id)
  if (id === 'ink') {
    return {
      preset: preset.backendPreset,
      colors: { ...preset.tokens },
    }
  }
  return {
    preset: preset.backendPreset,
    colors: {},
  }
}

export function resolveEffectiveTokens(theme: Theme): Record<string, string> {
  const active = detectActivePreset(theme)
  const base = getPreset(active).tokens
  const resolved: Record<string, string> = { ...base }
  for (const { key } of THEME_TOKENS) {
    const override = theme.colors[key]
    if (override && isValidHex(override)) {
      resolved[key] = normalizeHex(override)
    }
  }
  return resolved
}

export function contrastInkForHex(hex: string): string {
  const clean = hex.replace('#', '')
  const r = Number.parseInt(clean.slice(0, 2), 16)
  const g = Number.parseInt(clean.slice(2, 4), 16)
  const b = Number.parseInt(clean.slice(4, 6), 16)
  const luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255
  return luminance > 0.54 ? '#0c0c0c' : '#ffffff'
}

export function applyThemeToDocument(theme: Theme): void {
  const root = document.documentElement
  const active = detectActivePreset(theme)
  root.dataset.theme = active
  const resolved = resolveEffectiveTokens(theme)
  for (const { key } of THEME_TOKENS) {
    const custom = theme.colors[key]
    if (custom && isValidHex(custom)) {
      root.style.setProperty('--' + key, normalizeHex(custom))
    } else if (active === 'ink') {
      root.style.setProperty('--' + key, resolved[key])
    } else {
      root.style.removeProperty('--' + key)
    }
  }
}

export function formatCssTokensSnippet(theme: Theme): string {
  const active = getPreset(detectActivePreset(theme))
  const resolved = resolveEffectiveTokens(theme)
  const lines = THEME_TOKENS.map(({ key }) => `  --${key}: ${resolved[key]};`)
  return `/* Moonshine — ${active.name} Palette */\n:root {\n  color-scheme: ${active.scheme};\n${lines.join('\n')}\n}\n`
}
