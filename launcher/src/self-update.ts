/** Moonshine's own updates, in the public version: one press looks, fetches, installs and opens the new one. */
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { setNotice } from './feedback'
import { t } from './i18n'
import { el, isBusyProcess } from './render'
import { state } from './state'

let busy = ''

export function drawUpdateButton(): void {
  const button = el<HTMLButtonElement>('moonshine-update')
  if (!button) return
  button.hidden = state.tab !== 'System' || state.subTab === 'Runtimes'
  button.disabled = !!busy || isBusyProcess() || state.runtimeBusy || !!state.setupBusy
  const label = button.querySelector('span')
  const text = busy || t('Update Moonshine')
  if (label && label.textContent !== text) label.textContent = text
}

export async function updateMoonshine(): Promise<void> {
  if (busy) return
  const say = (text: string) => { busy = text; drawUpdateButton() }
  say(t('Looking for an update…'))
  const stop = await listen<number>('moonshine-update', event => say(t('Downloading {0}%', event.payload)))
  try {
    const { status, version } = await invoke<{ status: 'unlinked' | 'current' | 'installing'; version: string }>('moonshine_update')
    if (status === 'installing') return say(t('Installing {0}…', version))
    setNotice(status === 'current' ? t('Moonshine {0} is the newest version.', version)
      : t('Updates are not online yet. You have Moonshine {0}.', version))
    say('')
  } catch (error) {
    setNotice(t('Moonshine was not updated: {0}', String(error)), true)
    say('')
  } finally {
    stop()
  }
}
