import { settings } from './settings.js'

let context
const placementBuffers = new Map()

function warmPlacementAudio() {
  if (!window.AudioContext) return
  context = new AudioContext()
  context.resume().catch(() => {})
  for (const name of [...SOUND_FILES.grass_place, ...SOUND_FILES.stone_place]) {
    fetch('/sounds/' + name + '.ogg')
      .then(response => response.arrayBuffer())
      .then(bytes => context.decodeAudioData(bytes))
      .then(buffer => placementBuffers.set(name, buffer))
      .catch(() => {})
  }
}
window.addEventListener('pointerdown', warmPlacementAudio, { once: true })

// These groups match the event entries in Minecraft's 26.2 sounds.json.
function stepVariants(material, count) {
  return Array.from({ length: count }, (_, i) => `${material}_step_${i + 1}`)
}

const SOUND_FILES = {
  stone_button: ['stone_button'],
  wood_button: ['wood_button'],
  fall_big: ['fallbig'],
  fall_small: ['fallsmall'],
  countdown_tick: ['countdown_tick'],
  chicken_egg: ['chicken_egg'],
  grass_break: ['grass_break_1', 'grass_break_2', 'grass_break_3', 'grass_break_4'],
  grass_place: ['grass_break_1', 'grass_break_2', 'grass_break_3', 'grass_break_4'],
  grass_step: stepVariants('grass', 6),
  stone_step: stepVariants('stone', 6),
  iron_step: stepVariants('iron', 4),
  wool_step: stepVariants('wool', 4),
  gravel_step: stepVariants('gravel', 4),
  wood_step: stepVariants('wood', 6),
  nether_wood_step: stepVariants('nether_wood', 5),
  sand_step: stepVariants('sand', 5),
  snow_step: stepVariants('snow', 4),
  netherrack_step: stepVariants('netherrack', 6),
  mud_step: stepVariants('mud', 6),
  nether_bricks_step: stepVariants('nether_bricks', 6),
  coral_block_step: stepVariants('coral_block', 6),
  shroomlight_step: stepVariants('shroomlight', 6),
  basalt_step: stepVariants('basalt', 6),
  wart_block_step: stepVariants('wart_block', 5),
  stone_break: ['stone_break_1', 'stone_break_2', 'stone_break_3', 'stone_break_4'],
  stone_place: ['stone_break_1', 'stone_break_2', 'stone_break_3', 'stone_break_4'],
  bow_shoot: ['bow'],
  bow_hit: ['bow_hit_1', 'bow_hit_2', 'bow_hit_3', 'bow_hit_4'],
  pearl_throw: ['bow'],
  player_hurt: ['player_hurt_1', 'player_hurt_2', 'player_hurt_3'],
  teleport: ['ender_teleport_1', 'ender_teleport_2'],
  pressure_plate: ['pressure_plate'],
  ui_click: ['ui_click']
}

export function playSound(event, { volume = 1, pitch = 1 } = {}) {
  const files = SOUND_FILES[event]
  if (!files) return
  const name = files[Math.floor(Math.random() * files.length)]
  const master = Math.max(0, Math.min(100, settings.masterVolume ?? 100)) / 100
  const buffer = placementBuffers.get(name)
  if (buffer && context.state === 'running') {
    const source = context.createBufferSource()
    const gain = context.createGain()
    source.buffer = buffer
    source.playbackRate.value = pitch
    gain.gain.value = volume * master
    source.connect(gain).connect(context.destination)
    source.start()
    return
  }
  const audio = new Audio(`/sounds/${name}.ogg`)
  audio.volume = Math.max(0, Math.min(1, volume)) * master
  audio.playbackRate = pitch
  // Browsers can reject a sound before the first player interaction.  Sound
  // playback is optional in that situation and becomes available on the next
  // normal interaction, so deliberately avoid an unhandled promise warning.
  audio.play().catch(() => {})
}
