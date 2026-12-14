import { CONFIG as C } from '../common/config.js'
import { settings, saveSettings } from '../common/settings.js'

const DEFS = {
  stick: { type: 'stick', item: 'stick', label: 'Stick' },
  bow: { type: 'bow', item: 'bow_standby', label: 'Bow' },
  pearl: { type: 'pearl', item: 'ender_pearl', label: 'Ender Pearl' },
  plate: { type: 'plate', item: 'gold_pressure_plate', label: 'Jump boost' },
  feather: { type: 'feather', item: 'feather', label: 'Speed boost' }
}

const listeners = []

export const defFor = (t) => (!t ? undefined : t === 'block' ? { type: 'block', block: C.PLACE_BLOCK } : DEFS[t])
export const onLoadout = (fn) => listeners.push(fn)

export const applyLoadout = () => {
  C.PLACE_BLOCK = settings.placeBlock
  C.HOTBAR.length = 0
  for (const t of settings.hotbar) C.HOTBAR.push(defFor(t))
  for (const fn of listeners) fn()
}

export const commitLoadout = (hotbar, block) => {
  if (hotbar) settings.hotbar = [...hotbar]
  if (block) settings.placeBlock = block
  saveSettings()
  applyLoadout()
}
