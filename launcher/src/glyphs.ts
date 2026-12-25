/** Moonshine's own letters for the presets, all cut from half moons. */
const shapes: Record<string, string> = {
  'series-s': 'M88 8V60H60A26 26 0 0 1 60 8ZM32 60H60A26 26 0 0 1 60 112H32Z',
  'series-x': 'M8 8A52 52 0 0 1 8 112ZM112 8A52 52 0 0 0 112 112Z',
  'ps5': 'M30 8H88V30H52V50H30ZM30 54H59A29 29 0 0 1 59 112H30Z',
  'ps5-pro': 'M14 8H72V30H36V50H14ZM14 54H43A29 29 0 0 1 43 112H14ZM93 8A19 19 0 0 1 93 46A19 19 0 0 1 93 8Z',
  // Three sliders: the one you set yourself.
  pc: 'M6 24H50V36H6ZM86 24H114V36H86ZM68 12A18 18 0 0 1 68 48A18 18 0 0 1 68 12ZM6 84H22V96H6ZM58 84H114V96H58ZM40 72A18 18 0 0 1 40 108A18 18 0 0 1 40 72Z',
}

export function glyph(id: string): string {
  return `<svg class="glyph" viewBox="0 0 120 120" aria-hidden="true"><path fill="currentColor" d="${shapes[id] ?? shapes.pc}"/></svg>`
}
