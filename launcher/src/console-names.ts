/** The four consoles and the four PC presets, apart from what picking one does, so any module can ask which is in use. */
import { state } from './state'

export const consoles = [
  { id: 'series-s', name: 'Series S', inside: '720p', hint: 'What a Series S renders: 720p sharpened to 1080p. The lightest of the four.' },
  { id: 'series-x', name: 'Series X', inside: '1440p', hint: 'What a Series X renders. Four times the pixels of Series S.' },
  { id: 'ps5', name: 'PS5', inside: '1440p', hint: 'The base PS5 looks like Series X, so this is the same picture.' },
  { id: 'ps5-pro', name: 'PS5 Pro', inside: '1440p', hint: '1440p sharpened to 4K, with ray-traced shadows and better bounced light. For cards with 12 GB or more.' },
] as const

/** Each is tuned for a card with this much memory (`pcEdit` in consoles.ts). */
export const pcPresets = [
  { id: 'pc-low', name: 'PC Low', label: 'Low', gb: 6, lines: 1080, moon: 0.18, hint: 'For 6 GB cards and older PCs. Lighter textures and quieter streets.' },
  { id: 'pc-medium', name: 'PC Medium', label: 'Medium', gb: 8, lines: 1080, moon: 0.42, hint: 'For 8 GB cards. Full textures and frame generation.' },
  { id: 'pc-high', name: 'PC High', label: 'High', gb: 12, lines: 1440, moon: 0.7, hint: 'For 12 GB cards. Series X detail and frame generation.' },
  { id: 'pc-ultra', name: 'PC Ultra', label: 'Ultra', gb: 16, lines: 2160, moon: 1, hint: 'For cards with 16 GB or more. PS5 Pro lighting, things keep their detail farther away, and frame generation.' },
] as const

export function activeConsole() {
  return [...consoles, ...pcPresets].find(c => c.name === state.config.activeProfile)
}
