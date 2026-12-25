/** The moon that stands for progress all over Moonshine: `lit` from 0 to 1. */
export function phasePath(lit: number, r = 50): string {
  const k = Math.max(0, Math.min(1, lit))
  if (k <= 0.001) return ''
  const x = Math.abs(1 - 2 * k) * r
  return `M0 ${-r}A${r} ${r} 0 0 1 0 ${r}A${x.toFixed(2)} ${r} 0 0 ${k < 0.5 ? 0 : 1} 0 ${-r}Z`
}

let serial = 0

/** Seas and craters are fixed. Only the light moves. */
export function moon(lit: number, className = ''): string {
  const id = 'moon-lit-' + ++serial
  return `<svg class="moon ${className}" viewBox="-52 -52 104 104" aria-hidden="true">
    <clipPath id="${id}"><path data-phase d="${phasePath(lit)}"/></clipPath>
    <circle class="moon-dark" r="50"/>
    <g clip-path="url(#${id})">
      <circle class="moon-light" r="50"/>
      <g class="moon-seas">
        <path d="M-26 -30Q-10 -40 2 -30T14 -12Q8 2 -6 -2T-28 -8Q-36 -20 -26 -30Z"/>
        <path d="M10 6Q26 0 32 12T22 32Q8 34 6 22T10 6Z"/>
        <path d="M-30 12Q-20 6 -14 16T-20 32Q-32 30 -34 22T-30 12Z"/>
        <circle cx="28" cy="-22" r="6"/><circle cx="-4" cy="30" r="4"/><circle cx="38" cy="-4" r="2.6"/>
        <circle cx="-40" cy="0" r="3"/><circle cx="14" cy="-38" r="3"/>
      </g>
    </g>
  </svg>`
}

export function setPhase(host: Element | null | undefined, lit: number): void {
  host?.querySelector('[data-phase]')?.setAttribute('d', phasePath(lit))
}

/** A treeline along the bottom of a 1200 × 200 view, the same every time. */
export function treeline(seed: number, base: number, height: number, step: number): string {
  let state = seed
  const random = () => (state = (state * 16807) % 2147483647) / 2147483647
  let path = 'M0 200'
  for (let x = 0; x < 1200;) {
    const width = step * (0.7 + random() * 0.7)
    const ground = base + 14 * Math.sin((x + seed) / 170) + 7 * Math.sin((x + seed) / 61)
    const top = ground - height * (0.45 + random() * 0.55)
    const mid = x + width / 2
    const tierAt = (tier: number): [number, number, number] =>
      [top + (ground - top) * tier / 3.4, width * (0.16 + 0.13 * tier), (ground - top) * 0.07]
    path += `L${x.toFixed(0)} ${ground.toFixed(0)}`
    for (const tier of [3, 2, 1]) {
      const [y, half, notch] = tierAt(tier)
      path += `L${(mid - half).toFixed(1)} ${y.toFixed(1)}L${(mid - half * 0.45).toFixed(1)} ${(y - notch).toFixed(1)}`
    }
    path += `L${mid.toFixed(1)} ${top.toFixed(1)}`
    for (const tier of [1, 2, 3]) {
      const [y, half, notch] = tierAt(tier)
      path += `L${(mid + half * 0.45).toFixed(1)} ${(y - notch).toFixed(1)}L${(mid + half).toFixed(1)} ${y.toFixed(1)}`
    }
    x += width * 0.8
    path += `L${x.toFixed(0)} ${ground.toFixed(0)}`
  }
  return path + 'L1200 200Z'
}
