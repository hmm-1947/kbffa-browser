import { settings } from './settings.js'

let context
const soundBuffers = new Map()

function warmAudio() {
  if (!window.AudioContext) return
  if (context) {
    if (context.state === 'suspended') context.resume().catch(() => {})
    return
  }
  context = new AudioContext()
  context.resume().catch(() => {})
  const events = ['grass_place', 'stone_place', 'grass_step', 'stone_step', 'wood_step', 'fall_small', 'fall_big', 'player_hurt']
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

const splashBuffers = new Map()

export function playWaterSplash(hardLanding) {
  if (context?.state !== 'running') return
  const duration = hardLanding ? 0.4 : 0.22
  const master = Math.max(0, Math.min(100, settings.masterVolume ?? 100)) / 100
  let buffer = splashBuffers.get(hardLanding)
  if (!buffer) {
    buffer = context.createBuffer(1, Math.ceil(context.sampleRate * duration), context.sampleRate)
    const samples = buffer.getChannelData(0)
    let foam = 0
    for (let i = 0; i < samples.length; i++) {
      const t = i / context.sampleRate
      const noise = Math.random() * 2 - 1
      foam = 0.82 * foam + 0.18 * noise
      const impact = 0.35 * Math.exp(-t * 26) * Math.sin(2 * Math.PI * (155 * t - 210 * t * t))
      const ripples = 0.7 + 0.3 * Math.sin(2 * Math.PI * (23 * t + 50 * t * t))
      const spray = (0.48 * foam + 0.19 * noise) * ripples * Math.exp(-t * 11)
      samples[i] = (impact + spray) * Math.min(1, t * 340) * (1 - i / samples.length)
    }
    splashBuffers.set(hardLanding, buffer)
  }
  const splash = context.createBufferSource()
  const filter = context.createBiquadFilter()
  const gain = context.createGain()
  const now = context.currentTime
  splash.buffer = buffer
  filter.type = 'lowpass'
  filter.frequency.setValueAtTime(hardLanding ? 3900 : 2700, now)
  filter.frequency.exponentialRampToValueAtTime(500, now + duration)
  gain.gain.value = master * (hardLanding ? 0.9 : 0.5)
  splash.connect(filter).connect(gain).connect(context.destination)
  splash.start()
}

export function playDoorSound(open, volume) {
  if (context?.state !== 'running') return
  const name = open ? 'door-open' : 'door-close'
  let buffer = soundBuffers.get(name)
  if (!buffer) {
    buffer = context.createBuffer(1, Math.ceil(context.sampleRate * 0.26), context.sampleRate)
    const samples = buffer.getChannelData(0)
    const latchTime = open ? 0.02 : 0.14
    for (let i = 0; i < samples.length; i++) {
      const t = i / context.sampleRate
      const noise = Math.random() * 2 - 1
      const latch = t - latchTime
      const knock = latch >= 0 ? (0.28 * noise + 0.57 * Math.sin(latch * 820)) * Math.exp(-latch * 78) : 0
      const hinge = 0.14 * Math.sin(2 * Math.PI * (305 * t + (open ? 280 : -260) * t * t))
        * Math.sin(2 * Math.PI * 22 * t) * Math.exp(-t * 12)
      samples[i] = knock + hinge
    }
    soundBuffers.set(name, buffer)
  }
  const source = context.createBufferSource()
  const gain = context.createGain()
  const master = Math.max(0, Math.min(100, settings.masterVolume ?? 100)) / 100
  source.buffer = buffer
  gain.gain.value = master * volume
  source.connect(gain).connect(context.destination)
  source.start()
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
  const buffer = soundBuffers.get(name)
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
