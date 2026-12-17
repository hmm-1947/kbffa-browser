const COMMANDS = ['/bounty', '/changemap', '/help', '/kbffa', '/parkour']
const ADMIN_COMMANDS = ['/admin', '/admins', '/ban', '/deadmin', '/gamemode', '/give', '/hub', '/invis', '/kick', '/lobby', '/pardon', '/rank', '/tempban', '/tp']
const COLORS = ['aqua', 'blue', 'gold', 'gray', 'green', 'pink', 'purple', 'red', 'white', 'yellow']
const PLAYER_COMMANDS = ['/ban', '/kick', '/pardon', '/rank', '/tempban', '/tp']

export function chatCompletion(value, caret, players, admin, parkour = false) {
  if (!value.startsWith('/') || caret < 1) return null
  const before = value.slice(0, caret)
  const start = before.search(/\S*$/)
  const end = caret + (value.slice(caret).match(/^\S*/)?.[0].length ?? 0)
  const prefix = before.slice(start).toLowerCase()
  const words = before.slice(0, start).trim().toLowerCase().split(/\s+/)
  const [command] = words
  let choices = []
  if (start === 0) choices = admin ? [...COMMANDS, ...ADMIN_COMMANDS, ...(parkour ? ['/tplvl'] : [])] : COMMANDS
  else if (admin && command === '/gamemode' && words.length === 1) choices = ['creative', 'spectator', 'survival']
  else if (command === '/bounty' && words.length === 1) choices = ['add']
  else if (admin && command === '/give' && words.length === 1) choices = ['coin', 'enderpearl']
  else if ((command === '/bounty' && words[1] === 'add' && words.length === 2)
    || (admin && ((PLAYER_COMMANDS.includes(command) && words.length === 1)
    || (command === '/tp' && words.length === 2)
    || (command === '/give' && ['coin', 'enderpearl'].includes(words[1]) && words.length === 2)))) {
    choices = [...players].map(player => player.name)
  } else if (admin && command === '/rank' && words.length >= 3) choices = COLORS

  const matches = [...new Set(choices.filter(choice => choice.toLowerCase().startsWith(prefix)))].sort()
  if (!matches.length) return null
  return { start, end, matches }
}
