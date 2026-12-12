const COMMANDS = ['/changemap', '/hub', '/kbffa', '/lobby', '/parkour', '/vote']
const ADMIN_COMMANDS = ['/admin', '/ban', '/give', '/invis', '/kick', '/rank', '/tempban']
const COLORS = ['aqua', 'blue', 'gold', 'gray', 'green', 'pink', 'purple', 'red', 'white', 'yellow']
const PLAYER_COMMANDS = ['/admin', '/ban', '/kick', '/rank', '/tempban']

export function chatCompletion(value, caret, players, admin, adminMode) {
  if (!value.startsWith('/') || caret < 1) return null
  const before = value.slice(0, caret)
  const start = before.search(/\S*$/)
  const end = caret + (value.slice(caret).match(/^\S*/)?.[0].length ?? 0)
  const prefix = before.slice(start).toLowerCase()
  const words = before.slice(0, start).trim().toLowerCase().split(/\s+/)
  const [command] = words
  let choices = []
  if (start === 0) choices = admin
    ? [...COMMANDS, '/adminmode', ...(adminMode ? ADMIN_COMMANDS : [])] : COMMANDS
  else if (command === '/vote' && words.length === 1) choices = ['yes', 'no']
  else if (admin && command === '/adminmode' && words.length === 1) choices = ['on', 'off']
  else if (adminMode && command === '/give' && words.length === 1) choices = ['coin']
  else if (adminMode && ((PLAYER_COMMANDS.includes(command) && words.length === 1)
    || (command === '/give' && words[1] === 'coin' && words.length === 2))) {
    choices = [...players].map(player => {
      const guest = player.name.match(/^(\S+) \[Guest (#\d+)\]$/)
      if (!guest) return player.name
      return prefix && !prefix.startsWith('#') ? guest[1] : guest[2]
    })
  } else if (adminMode && command === '/rank' && words.length >= 3) choices = COLORS

  const matches = [...new Set(choices.filter(choice => choice.toLowerCase().startsWith(prefix)))].sort()
  if (!matches.length) return null
  return { start, end, matches }
}
