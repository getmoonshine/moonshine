/** Moonshine's version. The same as in `MOONSHINE_VERSION`, which the game's panels show. The public version has its own. */
export let MOONSHINE = '4.83'

export function setVersion(version: string | null | undefined): void {
  if (version) MOONSHINE = version
}
