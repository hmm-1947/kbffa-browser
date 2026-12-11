import fs from 'node:fs'
import path from 'node:path'
import zlib from 'node:zlib'
import { fileURLToPath } from 'node:url'
import { parseNbt } from './anvil.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const data = path.join(root, '.pkimport', 'Parkour Paradise 3', 'data')
const read = (f) => parseNbt(zlib.gunzipSync(fs.readFileSync(path.join(data, f))))
const sb = read('minecraft/scoreboard.dat').data
const scores = {}
for (const o of sb.Objectives || []) scores[o.Name] = {}
for (const s of sb.PlayerScores || []) {
  if (s.Score === undefined) continue
  ;(scores[s.Objective] ||= {})[s.Name] = s.Score
}
const sched = read('minecraft/scheduled_events.dat').data
const storage = {}
for (const f of ['time/command_storage.dat', 'minecraft/command_storage.dat']) {
  try { Object.assign(storage, read(f).data.contents || {}) } catch {}
}
const out = { scores, objectives: Object.keys(scores), scheduled: sched, storage }
fs.writeFileSync(path.join(root, 'public', 'maps', 'parkour-state.json'), JSON.stringify(out))
console.log('objectives', out.objectives.length, 'scores', Object.values(scores).reduce((a, b) => a + Object.keys(b).length, 0), JSON.stringify(sched).slice(0, 300))
