import { settings } from './settings.js'

let context
let recordDest

export function getRecordingAudio() {
  if (!context) return null
  recordDest ??= context.createMediaStreamDestination()
  return recordDest.stream
}
const soundBuffers = new Map()

function warmAudio() {
  if (!window.AudioContext) return
  if (context) {
    if (context.state === 'suspended') context.resume().catch(() => {})
    return
  }
  context = new AudioContext()
  context.resume().catch(() => {})
  const events = ['grass_place', 'stone_place', 'grass_step', 'stone_step', 'wood_step', 'fall_small', 'fall_big', 'player_hurt', 'water_entry', 'water_landing', 'door_open', 'door_close', 'bounty_xp', 'arrow_hit_player', 'tnt_blast']
  for (const name of new Set(events.flatMap(event => SOUND_FILES[event]))) {
    fetch('/sounds/' + name + '.ogg')
      .then(response => response.arrayBuffer())
      .then(bytes => context.decodeAudioData(bytes))
      .then(buffer => soundBuffers.set(name, buffer))
      .catch(() => {})
  }
}
window.addEventListener('pointerdown', warmAudio, { once: true })
window.addEventListener('keydown', warmAudio, { once: true })

export function playWaterSplash(hardLanding) {
  playSound(hardLanding ? 'water_landing' : 'water_entry', {
    volume: hardLanding ? 0.85 : 0.65
  })
}

export function playDoorSound(open, volume) {
  playSound(open ? 'door_open' : 'door_close', { volume })
}

// These groups match the event entries in Minecraft's 26.2 sounds.json.
function stepVariants(material, count) {
  return Array.from({ length: count }, (_, i) => `${material}_step_${i + 1}`)
}

const SOUND_FILES = {
  stone_button: ['stone_button'],
  wood_button: ['wood_button'],
  fall_big: ['fallbig'],
  fall_small: ['fallsmall'],
  water_entry: ['water_splash_1', 'water_splash_2'],
  water_landing: ['water_heavy_splash'],
  door_open: ['door_open'],
  door_close: ['door_close'],
  countdown_tick: ['countdown_tick'],
  bounty_xp: ['bounty_xp'],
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
  arrow_hit_player: ['arrow_hit_player'],
  tnt_blast: ['tnt_blast'],
  pearl_throw: ['bow'],
  player_hurt: ['player_hurt_1', 'player_hurt_2', 'player_hurt_3'],
  teleport: ['ender_teleport_1', 'ender_teleport_2'],
  pressure_plate: ['pressure_plate'],
  ui_click: ['ui_click']
}

export function playSound(event, { volume = 1, pitch = 1, pan = 0 } = {}) {
  const files = SOUND_FILES[event]
  if (!files) return
  const name = files[Math.floor(Math.random() * files.length)]
  const master = Math.max(0, Math.min(100, settings.masterVolume ?? 100)) / 100
  const buffer = soundBuffers.get(name)
  if (buffer && context.state === 'running') {
    const source = context.createBufferSource()
    const gain = context.createGain()
    source.buffer = buffer
    source.playbackRate.value = pitch
    gain.gain.value = volume * master
    source.connect(gain)
    let output = gain
    if (pan && context.createStereoPanner) {
      output = context.createStereoPanner()
      output.pan.value = pan
      gain.connect(output)
    }
    output.connect(context.destination)
    if (recordDest) output.connect(recordDest)
    source.start()
    return
  }
  const audio = new Audio(`/sounds/${name}.ogg`)
  audio.volume = Math.max(0, Math.min(1, volume)) * master
  if (event === 'arrow_hit_player') audio.preservesPitch = false
  audio.playbackRate = pitch
  // Browsers can reject a sound before the first player interaction.  Sound
  // playback is optional in that situation and becomes available on the next
  // normal interaction, so deliberately avoid an unhandled promise warning.
  audio.play().catch(() => {})
}
