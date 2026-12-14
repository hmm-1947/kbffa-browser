(() => {
  const $ = (s, r = document) => r.querySelector(s)
  const $$ = (s, r = document) => [...r.querySelectorAll(s)]
  const esc = v => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]))
  const tz = -new Date().getTimezoneOffset()
  const fmt = n => Number(n || 0).toLocaleString()
  const date = t => t ? new Date(t).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '-'
  const clock = t => new Date(t).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
  const dur = ms => {
    const s = Math.max(0, Math.floor((ms || 0) / 1000))
    if (s < 60) return s + 's'
    const m = Math.floor(s / 60)
    if (m < 60) return m + 'm'
    const h = Math.floor(m / 60)
    return h < 48 ? `${h}h ${m % 60}m` : `${Math.floor(h / 24)}d ${h % 24}h`
  }
  const ago = t => t ? (Date.now() - t < 60000 ? 'just now' : dur(Date.now() - t) + ' ago') : '-'
  const hourName = h => `${h % 12 || 12} ${h < 12 ? 'AM' : 'PM'}`
  const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
  const HOURS = Array.from({ length: 24 }, (_, h) => hourName(h))
  const COLORS = ['#22d3ee', '#a78bfa', '#34d399', '#fbbf24', '#fb7185', '#60a5fa', '#f472b6', '#4ade80', '#fb923c', '#818cf8', '#2dd4bf', '#e879f9']

  const icon = d => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`
  const ICONS = {
    overview: 'M3 3h8v8H3zM13 3h8v5h-8zM13 12h8v9h-8zM3 15h8v6H3z',
    live: 'M3 12h4l3-8 4 16 3-8h4',
    players: 'M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM2 21v-1a6 6 0 0 1 14 0v1M17 4a4 4 0 0 1 0 7M22 21v-1a6 6 0 0 0-4-5.6',
    joins: 'M3 3v18h18M7 15l4-5 4 3 5-7',
    chat: 'M21 12a8 8 0 0 1-8 8H4l2-3a8 8 0 1 1 15-5z',
    combat: 'M14 4h6v6L9 21l-6-6zM14 14l6 6',
    commands: 'M4 6l6 6-6 6M12 19h8',
    admins: 'M12 2 4 6v6c0 5 3.4 8.5 8 10 4.6-1.5 8-5 8-10V6z',
    bans: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM5.6 5.6l12.8 12.8',
    server: 'M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01',
    clock: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 3',
    peak: 'M3 20l7-12 4 6 2-3 5 9z',
  }
  const PAGES = [
    ['Dashboard', [['overview', 'Overview'], ['live', 'Live now'], ['joins', 'Joins & peaks']]],
    ['People', [['players', 'Players'], ['chat', 'Chat history'], ['combat', 'Combat']]],
    ['Moderation', [['commands', 'Admin commands'], ['admins', 'Admins & logins'], ['bans', 'Bans']]],
    ['System', [['server', 'Server']]],
  ]
  const RANGED = ['overview', 'joins']
  const AUTO = { live: 5000, overview: 30000, server: 5000 }

  let days = 30
  let charts = []
  let timer = 0
  let renderId = 0
  let signedIn = false
  let firebaseConfig = null

  async function api(path, params = {}, body, attempt = 0) {
    const query = new URLSearchParams(params).toString()
    const res = await fetch(`/admin-api/${path}${query ? '?' + query : ''}`, {
      method: body ? 'POST' : 'GET',
      cache: 'no-store',
      credentials: 'same-origin',
      headers: body ? { 'content-type': 'application/json' } : {},
      body: body ? JSON.stringify(body) : undefined,
    })
    const data = await res.json().catch(() => ({}))
    if (res.status >= 500 && attempt < 2 && path !== 'logout') {
      await new Promise(done => setTimeout(done, 800 * (attempt + 1)))
      return api(path, params, body, attempt + 1)
    }
    if (res.status === 401 && path !== 'login' && signedIn) showLogin()
    if (!res.ok) throw Object.assign(new Error(data.error || `Request failed (${res.status})`), { status: res.status })
    return data
  }

  function toast(text) {
    const el = document.createElement('div')
    el.className = 'toast fade'
    el.textContent = text
    document.body.append(el)
    setTimeout(() => el.remove(), 2500)
  }

  const colorOf = name => COLORS[[...String(name || '?')].reduce((a, c) => a + c.charCodeAt(0), 0) % COLORS.length]
  const avatar = (name, cls = '') => `<span class="avatar ${cls}" style="background:${colorOf(name)}">${esc(String(name || '?')[0].toUpperCase())}</span>`
  const link = (key, name) => key ? `<a href="#player/${encodeURIComponent(key)}">${esc(name)}</a>` : esc(name || '-')
  const who = (key, name, sub) => `<div class="who">${avatar(name)}<div><b>${link(key, name)}</b>${sub ? `<small>${esc(sub)}</small>` : ''}</div></div>`
  const badge = (text, color = 'gray') => `<span class="badge b-${color}">${esc(text)}</span>`
  const srvBadge = s => badge(s === 'parkour' ? 'Parkour' : 'KBFFA', s === 'parkour' ? 'violet' : 'cyan')
  const copy = text => text ? `<button class="copy" data-copy="${esc(text)}">copy</button>` : ''
  const empty = text => `<div class="empty">${esc(text || 'No data recorded yet')}</div>`
  const card = (title, hint, body, extra = '') => `<div class="card ${extra}"><h3>${esc(title)}</h3><div class="hint">${esc(hint)}</div>${body}</div>`
  const chartBox = (id, cls = '') => `<div class="chart-box ${cls}"><canvas id="${id}"></canvas></div>`
  const kpi = (ic, color, value, label, note = '') => `<div class="card kpi"><div class="ico c-${color}">${icon(ICONS[ic])}</div><div><div class="val">${esc(value)}</div><div class="lbl">${esc(label)}</div>${note ? `<div class="note">${esc(note)}</div>` : ''}</div></div>`
  const table = (heads, rows, none) => rows.length
    ? `<div class="table-wrap"><table><thead><tr>${heads.map(h => `<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map(r => `<tr>${r.map(c => `<td>${c}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`
    : empty(none)
  const ranks = (rows, value = r => fmt(r.count), amount = r => r.count) => {
    if (!rows || !rows.length) return empty()
    const max = Math.max(1, ...rows.map(amount))
    return `<div class="rank-list">${rows.map((r, i) => `<div class="rank-row"><span class="n">${i + 1}</span><span>${link(r.key, r.name)}</span><b>${esc(value(r))}</b><div class="bar"><i style="width:${amount(r) / max * 100}%"></i></div></div>`).join('')}</div>`
  }
  const chatList = items => items.length
    ? `<div class="chat-list">${items.map(c => `<div class="chat-msg">${avatar(c.name)}<div><div class="meta"><b>${link(c.key, c.name)}</b>${srvBadge(c.srv)}${c.admin ? badge('admin', 'amber') : ''}${c.hidden ? badge('invisible') : ''}<span>${date(c.t)}</span></div><div class="text">${esc(c.msg)}</div></div></div>`).join('')}</div>`
    : empty('No chat messages')
  const commandTable = items => table(['When', 'Who', 'Gmail', 'Command', 'Result', 'Server'], items.map(c => [
    date(c.t), link(c.key, c.name), esc(c.email || '-'), `<span class="mono">${esc(c.cmd)}</span>`,
    `${badge(c.ok ? 'ok' : 'failed', c.ok ? 'green' : 'red')} <span class="muted">${esc(c.res)}</span>`, srvBadge(c.srv),
  ]), 'No commands')
  const fightTable = items => table(['When', 'Killer', 'Victim', 'Server'], items.map(d => [date(d.t), link(d.kkey, d.killer || 'Environment'), link(d.vkey, d.victim), srvBadge(d.srv)]), 'No fights')

  function chart(id, type, labels, datasets, options = {}) {
    const el = document.getElementById(id)
    if (!el || !window.Chart) return
    const round = type === 'doughnut' || type === 'polarArea' || type === 'radar'
    const sets = datasets.map((d, i) => {
      const color = d.color || COLORS[i]
      if (type === 'doughnut' || type === 'polarArea') return { ...d, backgroundColor: COLORS.map(c => type === 'polarArea' ? c + '99' : c), borderWidth: 0 }
      return { borderColor: color, backgroundColor: type === 'bar' ? color + 'cc' : color + '2b', borderWidth: type === 'bar' ? 0 : 2, borderRadius: 6, fill: type !== 'bar', tension: 0.35, pointRadius: 0, pointHitRadius: 12, ...d }
    })
    const grid = { color: 'rgba(255,255,255,.06)' }
    const scales = round ? (type === 'doughnut' ? {} : { r: { grid, angleLines: grid, ticks: { display: false } } }) : {
      x: { grid: { display: false }, stacked: options.stacked, ticks: { maxRotation: 0, autoSkip: true, maxTicksLimit: 12 } },
      y: { grid, stacked: options.stacked, beginAtZero: true, ticks: { precision: 0 } },
    }
    charts.push(new Chart(el, {
      type,
      data: { labels, datasets: sets },
      options: {
        responsive: true, maintainAspectRatio: false, animation: options.animate === false ? false : { duration: 500 },
        interaction: { mode: 'index', intersect: false },
        indexAxis: options.horizontal ? 'y' : 'x',
        cutout: type === 'doughnut' ? '68%' : undefined,
        plugins: { legend: { display: sets.length > 1 || type === 'doughnut', position: 'bottom', labels: { usePointStyle: true, boxWidth: 8 } } },
        scales,
      },
    }))
  }

  const heatmap = rows => {
    const max = Math.max(1, ...rows.flat())
    const head = '<span></span>' + Array.from({ length: 24 }, (_, h) => `<span class="hl">${h % 3 ? '' : h}</span>`).join('')
    const body = rows.map((r, d) => `<span class="lab">${DAYS[d]}</span>` + r.map((v, h) => `<span class="cell" title="${DAYS[d]} ${hourName(h)}: ${v} joins" style="background:rgba(34,211,238,${v ? 0.15 + 0.8 * v / max : 0.05})"></span>`).join('')).join('')
    return `<div class="heat">${head}${body}</div><div class="legend">Quiet <i></i> Busy</div>`
  }

  const concurrency = (o, animate) => chart('c-online', 'line', o.concurrency.map(p => days <= 1 ? clock(p[0]) : new Date(p[0]).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: 'numeric' })), [
    { label: 'KBFFA', data: o.concurrency.map(p => p[1]), tension: 0.15 },
    { label: 'Parkour', data: o.concurrency.map(p => p[2]), tension: 0.15 },
  ], { animate, stacked: true })

  const VIEWS = {}

  VIEWS.overview = async (view, { silent }) => {
    const o = await api('overview', { tz, days })
    const t = o.totals || {}, w = o.windows, p = o.peak, s = o.server
    return () => {
      view.innerHTML = `
        <div class="grid g4">
          ${kpi('live', 'green', fmt(s.online), 'Online right now', `${s.kbffa} KBFFA, ${s.parkour} parkour`)}
          ${kpi('players', 'cyan', fmt(t.players), 'Players ever seen', `${fmt(t.accounts)} Google, ${fmt(t.guests)} guest`)}
          ${kpi('joins', 'violet', fmt(t.joins), 'Total joins', `${fmt(w.joins24h)} in 24h, ${fmt(w.joins7d)} in 7d`)}
          ${kpi('peak', 'amber', fmt(p.allTime), 'Peak players online', p.allTimeAt ? date(p.allTimeAt) : 'No peak yet')}
          ${kpi('clock', 'blue', p.joinHourCount ? hourName(p.joinHour) : '-', 'Busiest join hour', p.joinHourCount ? `\${DAYS[p.joinWeekday]} is the busiest day` : 'No joins yet')}
          ${kpi('chat', 'rose', fmt(t.chats), 'Chat messages', `${fmt(t.commands)} commands run`)}
          ${kpi('combat', 'violet', fmt(t.deaths), 'Deaths recorded', `${fmt(w.deathsRange)} in ${days}d`)}
          ${kpi('commands', 'cyan', fmt(t.adminCommands), 'Admin commands', `Uptime ${dur(s.uptimeSec * 1000)}`)}
        </div>
        ${card('Players online over time', `Last ${days} day(s)`, chartBox('c-online', 'tall'))}
        <br>
        <div class="grid g21">
          ${card('Daily joins', 'Joins, unique players and first-timers', chartBox('c-daily'))}
          ${card('Account type', 'Joins by sign-in method', chartBox('c-kind'))}
        </div>
        <div class="grid g3">
          ${card('Recent joins', 'Newest first', `<div class="feed">${o.recent.joins.map(j => `<div class="feed-item"><time>${clock(j.t)}</time><span>${link(j.key, j.name)} ${srvBadge(j.srv)} ${j.new ? badge('new', 'green') : ''} ${j.online ? badge('online', 'blue') : ''}</span></div>`).join('') || empty()}</div>`)}
          ${card('Recent chat', 'Latest messages', `<div class="feed">${o.recent.chat.map(c => `<div class="feed-item"><time>${clock(c.t)}</time><span><b>${link(c.key, c.name)}</b>: ${esc(c.msg)}</span></div>`).join('') || empty()}</div>`)}
          ${card('Recent admin commands', 'Latest actions', `<div class="feed">${o.recent.adminCommands.map(c => `<div class="feed-item"><time>${clock(c.t)}</time><span><b>${link(c.key, c.name)}</b> <span class="mono">${esc(c.cmd)}</span></span></div>`).join('') || empty()}</div>`)}
        </div>`
      concurrency(o, !silent)
      chart('c-daily', 'bar', o.daily.map(d => d.day.slice(5)), [
        { label: 'Joins', data: o.daily.map(d => d.joins) },
        { label: 'Unique', data: o.daily.map(d => d.unique) },
        { label: 'New', data: o.daily.map(d => d.new) },
      ], { animate: !silent })
      chart('c-kind', 'doughnut', ['Google', 'Guest'], [{ data: [w.accountJoins, w.guestJoins] }], { animate: !silent })
    }
  }

  VIEWS.joins = async view => {
    const o = await api('overview', { tz, days })
    const w = o.windows, p = o.peak, s = o.session
    return () => {
      view.innerHTML = `
        <div class="grid g4">
          ${kpi('joins', 'cyan', fmt(w.joinsRange), `Joins in ${days}d`, `${fmt(w.uniqueRange)} unique players`)}
          ${kpi('players', 'green', fmt(w.newRange), 'First-time joins', `${fmt(w.returningRange)} returning`)}
          ${kpi('peak', 'amber', fmt(p.range), `Peak online in ${days}d`, p.rangeAt ? date(p.rangeAt) : '-')}
          ${kpi('clock', 'violet', dur(s.avgMs), 'Average session', `Median ${dur(s.medianMs)}, longest ${dur(s.longestMs)}`)}
        </div>
        ${card('When people join', 'Day of week against hour, in your time zone', heatmap(o.heatmap))}
        <br>
        <div class="grid g2">
          ${card('Joins by hour', p.joinHourCount ? `Peak: ${hourName(p.joinHour)} (${p.joinHourCount} joins)` : 'No joins yet', chartBox('c-hour'))}
          ${card('Joins by weekday', p.joinWeekdayCount ? `Peak: ${DAYS[p.joinWeekday]} (${p.joinWeekdayCount} joins)` : 'No joins yet', chartBox('c-week'))}
          ${card('Session length', 'How long people stay', chartBox('c-len'))}
          ${card('New vs returning', `Last ${days} day(s)`, chartBox('c-new'))}
          ${card('Game mode', 'Joins per server', chartBox('c-srv'))}
          ${card('Most frequent visitors', 'By number of sessions', ranks(o.top.frequent))}
        </div>
        ${card('Join log', 'Latest joins', table(['When', 'Player', 'Gmail', 'Server', 'Status'], o.recent.joins.map(j => [date(j.t), who(j.key, j.name), esc(j.email || (j.guest ? 'Guest' : '-')), srvBadge(j.srv), j.online ? badge('online', 'green') : badge('left')])))}`
      chart('c-hour', 'bar', HOURS, [{ label: 'Joins', data: o.byHour }])
      chart('c-week', 'polarArea', DAYS, [{ label: 'Joins', data: o.byWeekday }])
      chart('c-len', 'bar', ['<1m', '1-4m', '5-14m', '15-29m', '30-59m', '1-2h', '2h+'], [{ label: 'Sessions', data: s.histogram, color: COLORS[1] }])
      chart('c-new', 'doughnut', ['New', 'Returning'], [{ data: [w.newRange, w.returningRange] }])
      chart('c-srv', 'doughnut', ['KBFFA', 'Parkour'], [{ data: [w.arenaJoins, w.parkourJoins] }])
    }
  }

  VIEWS.live = async view => {
    const d = await api('live')
    const s = d.server
    return () => {
      view.innerHTML = `
        <div class="grid g4">
          ${kpi('live', 'green', fmt(s.online), 'Players online')}
          ${kpi('combat', 'cyan', fmt(s.kbffa), 'In KBFFA')}
          ${kpi('joins', 'violet', fmt(s.parkour), 'In parkour')}
          ${kpi('server', 'amber', fmt(s.connections), 'Open connections', `${s.detached} reconnecting`)}
        </div>
        ${card('Who is playing', 'Refreshes every 5 seconds', table(['Player', 'Gmail', 'Server', 'Mode', 'Ping', 'Health', 'K / D', 'Streak', 'Position', 'Online for', 'IP'], d.players.map(p => [
          who(p.key, p.name, [p.admin && 'admin', p.invisible && 'invisible'].filter(Boolean).join(', ')),
          esc(p.email || (p.guest ? 'Guest' : '-')) + copy(p.email), srvBadge(p.srv),
          badge(p.alive ? p.mode : 'dead', p.alive ? 'blue' : 'red'), `${Math.round(p.ping || 0)} ms`,
          Math.round(p.health * 10) / 10, `${p.kills} / ${p.deaths}`, p.streak, `<span class="mono">${esc(p.pos.join(', '))}</span>`,
          dur(d.now - p.since), `<span class="mono">${esc(p.ip)}</span>`,
        ]), 'Nobody is online right now'))}`
    }
  }

  const PLAYER_COLS = [
    ['name', 'Player', p => p.name.toLowerCase()],
    ['email', 'Gmail', p => p.email || ''],
    ['online', 'Status', p => p.online ? 1 : 0],
    ['lastSeen', 'Last seen', p => p.lastSeen || 0],
    ['firstSeen', 'First joined', p => p.firstSeen || 0],
    ['sessions', 'Sessions', p => p.sessions],
    ['playtime', 'Playtime', p => p.playtimeMs],
    ['kills', 'Kills', p => p.stats.kills],
    ['deaths', 'Deaths', p => p.stats.deaths],
    ['kd', 'K/D', p => p.stats.kd],
    ['coins', 'Coins', p => p.stats.coins],
    ['chats', 'Chats', p => p.chats],
  ]

  VIEWS.players = async view => {
    const { players } = await api('players')
    return () => {
      const state = { q: '', filter: 'all', sort: 'lastSeen', dir: -1, page: 0 }
      view.innerHTML = `
        <div class="card">
          <div class="toolbar">
            <input id="pq" class="input search" placeholder="Search name, Gmail or IP">
            <select id="pf" class="input"><option value="all">Everyone</option><option value="online">Online</option><option value="google">Google accounts</option><option value="guest">Guests</option><option value="admin">Admins</option></select>
            <button id="csv" class="btn small">Export CSV</button>
          </div>
          <div id="ptable"></div>
        </div>`
      const filtered = () => {
        const col = PLAYER_COLS.find(c => c[0] === state.sort)[2]
        return players.filter(p => {
          if (state.filter === 'online' && !p.online) return false
          if (state.filter === 'google' && p.guest) return false
          if (state.filter === 'guest' && !p.guest) return false
          if (state.filter === 'admin' && !p.admin) return false
          return [p.name, p.email, ...(p.names || []), ...(p.ips || [])].join(' ').toLowerCase().includes(state.q)
        }).sort((a, b) => (col(a) > col(b) ? 1 : col(a) < col(b) ? -1 : 0) * state.dir)
      }
      const draw = () => {
        const rows = filtered()
        const pages = Math.max(1, Math.ceil(rows.length / 25))
        state.page = Math.min(state.page, pages - 1)
        const shown = rows.slice(state.page * 25, state.page * 25 + 25)
        $('#ptable').innerHTML = shown.length ? `
          <div class="table-wrap"><table><thead><tr>${PLAYER_COLS.map(c => `<th class="sortable" data-sort="${c[0]}">${c[1]} ${state.sort === c[0] ? (state.dir > 0 ? '▲' : '▼') : ''}</th>`).join('')}</tr></thead>
          <tbody>${shown.map(p => `<tr class="click" data-key="${esc(p.key)}">
            <td>${who(p.key, p.name, p.admin ? 'admin' : '')}</td><td>${esc(p.email || (p.guest ? 'Guest' : 'Not seen yet'))}</td>
            <td>${p.online ? badge('online', 'green') : badge('offline')}</td><td>${ago(p.lastSeen)}</td><td>${date(p.firstSeen)}</td>
            <td>${fmt(p.sessions)}</td><td>${dur(p.playtimeMs)}</td><td>${fmt(p.stats.kills)}</td><td>${fmt(p.stats.deaths)}</td>
            <td>${p.stats.kd.toFixed(2)}</td><td>${fmt(p.stats.coins)}</td><td>${fmt(p.chats)}</td></tr>`).join('')}</tbody></table></div>
          <div class="pager"><span>${fmt(rows.length)} players, page ${state.page + 1} of ${pages}</span><span class="btns"><button class="btn small" data-page="-1">Previous</button><button class="btn small" data-page="1">Next</button></span></div>` : empty('No players match')
        $$('[data-sort]', view).forEach(th => th.onclick = () => {
          state.dir = state.sort === th.dataset.sort ? -state.dir : -1
          state.sort = th.dataset.sort
          draw()
        })
        $$('[data-key]', view).forEach(tr => tr.onclick = () => location.hash = 'player/' + encodeURIComponent(tr.dataset.key))
        $$('[data-page]', view).forEach(b => b.onclick = () => {
          state.page = Math.max(0, state.page + Number(b.dataset.page))
          draw()
        })
      }
      $('#pq').oninput = e => { state.q = e.target.value.trim().toLowerCase(); state.page = 0; draw() }
      $('#pf').onchange = e => { state.filter = e.target.value; state.page = 0; draw() }
      $('#csv').onclick = () => {
        const cell = v => {
          let s = String(v ?? '')
          if (/^[=+\-@\t\r]/.test(s)) s = "'" + s
          return `"${s.replace(/"/g, '""')}"`
        }
        const head = ['name', 'gmail', 'guest', 'firstSeen', 'lastSeen', 'sessions', 'playtimeMinutes', 'kills', 'deaths', 'coins', 'chats', 'ips']
        const lines = filtered().map(p => [p.name, p.email, p.guest, p.firstSeen ? new Date(p.firstSeen).toISOString() : '', p.lastSeen ? new Date(p.lastSeen).toISOString() : '', p.sessions, Math.round(p.playtimeMs / 60000), p.stats.kills, p.stats.deaths, p.stats.coins, p.chats, (p.ips || []).join(' ')].map(cell).join(','))
        const a = document.createElement('a')
        a.href = URL.createObjectURL(new Blob([[head.join(','), ...lines].join('\n')], { type: 'text/csv' }))
        a.download = 'kbffa-players.csv'
        a.click()
        URL.revokeObjectURL(a.href)
      }
      draw()
    }
  }

  VIEWS.player = async (view, { arg }) => {
    const d = await api('player', { key: arg, tz })
    const p = d.player, h = d.history, m = d.moderation, st = p.stats
    return () => {
      $('#title').textContent = p.name
      const rank = m?.rank ? (m.rank.name || m.rank.label || JSON.stringify(m.rank)) : '-'
      const rows = [
        ['Gmail', esc(p.email || (p.guest ? 'Guest, no Gmail' : 'Not seen since tracking began')) + copy(p.email)],
        ['Account ID', esc(p.uid || '-') + copy(p.uid)],
        ['Names used', esc((p.names || []).join(', '))],
        ['IP addresses', esc((p.ips || []).join(', ') || '-')],
        ['First joined', date(p.firstSeen)],
        ['Last seen', p.online ? 'Online now' : `${date(p.lastSeen)} (${ago(p.lastSeen)})`],
        ['Rank', esc(rank)],
        ['Ban', m?.banned ? (m.permanent ? 'Permanent' : 'Until ' + date(m.banUntil)) : 'Not banned'],
      ]
      if (d.live) rows.push(['Live', `${srvBadge(d.live.srv)} ${Math.round(d.live.ping || 0)} ms, at ${esc(d.live.pos.join(', '))}`])
      view.innerHTML = `
        <a class="back" href="#players">← All players</a>
        <div class="card" style="margin-bottom:16px">
          <div class="profile-head">${avatar(p.name, 'lg')}<div><h2>${esc(p.name)}</h2>
            ${p.online ? badge('online', 'green') : badge('offline')} ${p.guest ? badge('guest') : badge('Google', 'blue')} ${m?.admin || p.admin ? badge('admin', 'amber') : ''} ${m?.banned ? badge('banned', 'red') : ''}
          </div></div><br>
          <dl class="kv">${rows.map(r => `<dt>${r[0]}</dt><dd>${r[1]}</dd>`).join('')}</dl>
        </div>
        <div class="grid g4">
          ${kpi('joins', 'cyan', fmt(p.sessions), 'Sessions')}
          ${kpi('clock', 'violet', dur(p.playtimeMs), 'Playtime')}
          ${kpi('combat', 'rose', `${fmt(st.kills)} / ${fmt(st.deaths)}`, 'Kills / deaths', `K/D ${st.kd.toFixed(2)}`)}
          ${kpi('peak', 'amber', fmt(st.coins), 'Coins', `Bounty ${fmt(st.bounty)}`)}
          ${kpi('live', 'green', fmt(st.maxStreak), 'Best kill streak')}
          ${kpi('server', 'blue', fmt(st.blocks), 'Blocks placed', `${fmt(st.pearls)} pearls thrown`)}
          ${kpi('chat', 'violet', fmt(p.chats), 'Chat messages')}
          ${kpi('commands', 'cyan', fmt(p.cmds), 'Commands', `${fmt(p.adminCmds)} as admin`)}
        </div>
        <div class="grid g2">
          ${card('Playtime per day', 'Last 30 days, in minutes', chartBox('p-activity'))}
          ${card('Join hours', 'When this player usually joins', chartBox('p-hours'))}
          ${card('Favourite victims', 'Most kills against', ranks(h.combat.topVictims))}
          ${card('Nemeses', 'Killed by most', ranks(h.combat.topKillers))}
        </div>
        <div class="card">
          <div class="tabs"><button data-tab="sessions" class="on">Sessions</button><button data-tab="chats">Chat</button><button data-tab="commands">Commands</button><button data-tab="fights">Fights</button></div>
          <div id="tab"></div>
        </div>`
      const tabs = {
        sessions: () => table(['Joined', 'Left', 'Length', 'Server', 'Name', 'Gmail', 'K / D', 'IP'], h.sessions.map(s => [date(s.start), s.online ? badge('online', 'green') : date(s.end), dur(s.durationMs ?? ((s.end || Date.now()) - s.start)), srvBadge(s.srv), esc(s.name), esc(s.email || '-'), `${s.kills} / ${s.deaths}`, `<span class="mono">${esc(s.ip)}</span>`]), 'No sessions recorded'),
        chats: () => chatList(h.chats),
        commands: () => commandTable(h.commands),
        fights: () => fightTable(h.fights),
      }
      const show = name => {
        $('#tab').innerHTML = tabs[name]()
        $$('[data-tab]', view).forEach(b => b.classList.toggle('on', b.dataset.tab === name))
      }
      $$('[data-tab]', view).forEach(b => b.onclick = () => show(b.dataset.tab))
      show('sessions')
      chart('p-activity', 'bar', h.activity.map(a => a.day.slice(5)), [{ label: 'Minutes', data: h.activity.map(a => Math.round(a.ms / 60000)) }])
      chart('p-hours', 'bar', HOURS, [{ label: 'Joins', data: h.joinsByHour, color: COLORS[1] }])
    }
  }

  const debounce = fn => { let t; return () => { clearTimeout(t); t = setTimeout(fn, 300) } }

  VIEWS.chat = async view => () => {
    let limit = 100
    view.innerHTML = `
      <div class="card">
        <div class="toolbar">
          <input id="cq" class="input search" placeholder="Search messages or names">
          <select id="cs" class="input"><option value="">All servers</option><option value="kbffa">KBFFA</option><option value="parkour">Parkour</option></select>
          <button id="cr" class="btn small">Reload</button>
        </div>
        <div id="clist"></div>
        <div class="pager"><span id="ccount"></span><button id="cmore" class="btn small">Load more</button></div>
      </div>`
    const load = async () => {
      const d = await api('chat', { q: $('#cq')?.value || '', srv: $('#cs')?.value || '', limit })
      if (!$('#clist')) return
      $('#clist').innerHTML = chatList(d.items)
      $('#ccount').textContent = `Showing ${fmt(d.items.length)} of ${fmt(d.total)} messages`
      $('#cmore').classList.toggle('hidden', d.items.length >= d.total || limit >= 1000)
    }
    const run = () => load().catch(e => toast(e.message))
    $('#cq').oninput = debounce(run)
    $('#cs').onchange = run
    $('#cr').onclick = run
    $('#cmore').onclick = () => { limit = Math.min(1000, limit + 200); run() }
    run()
  }

  VIEWS.combat = async view => {
    const [o, k] = await Promise.all([api('overview', { tz, days }), api('kills', { limit: 200 })])
    return () => {
      view.innerHTML = `
        <div class="grid g3">
          ${card('Top killers', `Last ${days} days`, ranks(o.top.killers))}
          ${card('Most deaths', `Last ${days} days`, ranks(o.top.victims))}
          ${card('Most playtime', 'All time', ranks(o.top.playtime, r => dur(r.ms), r => r.ms))}
        </div>
        <div class="grid g2">
          ${card('Deaths by hour', 'When the fighting happens', chartBox('c-deaths'))}
          ${card('Top chatters', 'All time', ranks(o.top.chatters))}
        </div>
        ${card('Kill feed', `${fmt(k.all)} deaths recorded`, fightTable(k.items))}`
      chart('c-deaths', 'line', HOURS, [{ label: 'Deaths', data: o.deathsByHour, color: COLORS[4] }])
    }
  }

  VIEWS.commands = async view => () => {
    let adminOnly = true
    view.innerHTML = `
      <div class="grid g2">
        ${card('Most used commands', 'Matching the current filter', chartBox('c-usage'))}
        ${card('Most active', 'Commands per person', chartBox('c-actors'))}
      </div>
      <div class="card">
        <div class="tabs"><button data-mode="1" class="on">Admin commands</button><button data-mode="0">All commands</button></div>
        <div class="toolbar"><input id="kq" class="input search" placeholder="Search command or name"></div>
        <div id="klist"></div>
        <div class="pager"><span id="kcount"></span></div>
      </div>`
    const load = async () => {
      const d = await api('commands', { admin: adminOnly ? 1 : 0, q: $('#kq')?.value || '', limit: 500 })
      if (!$('#klist')) return
      $('#klist').innerHTML = commandTable(d.items)
      $('#kcount').textContent = `Showing ${fmt(d.items.length)} of ${fmt(d.total)} commands`
      charts.forEach(c => c.destroy())
      charts = []
      chart('c-usage', 'bar', d.usage.map(u => u.cmd), [{ label: 'Uses', data: d.usage.map(u => u.count) }], { horizontal: true })
      chart('c-actors', 'bar', d.actors.map(a => a.name), [{ label: 'Commands', data: d.actors.map(a => a.count), color: COLORS[1] }], { horizontal: true })
    }
    const run = () => load().catch(e => toast(e.message))
    $('#kq').oninput = debounce(run)
    $$('[data-mode]', view).forEach(b => b.onclick = () => {
      adminOnly = b.dataset.mode === '1'
      $$('[data-mode]', view).forEach(x => x.classList.toggle('on', x === b))
      run()
    })
    run()
  }

  VIEWS.admins = async view => {
    const d = await api('admins')
    return () => {
      view.innerHTML = `
        ${card('Administrators', 'Every Gmail address with admin access', table(['Gmail', 'Player', 'Access', 'Status', 'Last seen', 'Sessions', 'Admin commands'], d.admins.map(a => [
          esc(a.email) + copy(a.email), a.name ? who(a.key, a.name) : '-',
          a.sources.map(s => badge(s, s === 'built-in' ? 'violet' : 'amber')).join(' '),
          a.online ? badge('online', 'green') : badge('offline'), date(a.lastSeen), fmt(a.sessions), fmt(a.adminCmds),
        ])))}
        <br>
        ${d.revoked.length ? card('Revoked', 'Admin access removed', d.revoked.map(e => badge(e, 'red')).join(' ')) + '<br>' : ''}
        ${card('Panel sign-in attempts', 'Who tried to open this console', table(['When', 'Gmail', 'Method', 'IP', 'Result'], d.panelLogins.map(l => [
          date(l.t), esc(l.email || '-'), esc(l.method), `<span class="mono">${esc(l.ip)}</span>`, badge(l.ok ? 'allowed' : 'denied', l.ok ? 'green' : 'red'),
        ])))}`
    }
  }

  VIEWS.bans = async view => {
    const d = await api('bans')
    return () => {
      view.innerHTML = `
        <div class="grid g3">
          ${kpi('bans', 'rose', fmt(d.active), 'Active bans')}
          ${kpi('players', 'amber', fmt(d.bans.length), 'Players with ban history')}
          ${kpi('commands', 'violet', fmt(d.actions.length), 'Moderation actions')}
        </div>
        ${card('Bans', 'Latest ban state per player', table(['Player', 'Gmail', 'State', 'Until', 'By', 'When', 'Command'], d.bans.map(b => [
          link(b.key, b.name), esc(b.email || '-'), badge(b.active ? 'banned' : 'not banned', b.active ? 'red' : 'green'),
          b.active ? (b.permanent ? 'Permanent' : date(b.banUntil)) : '-', esc(b.byEmail || b.by), date(b.at), `<span class="mono">${esc(b.lastCommand)}</span>`,
        ]), 'No bans recorded'))}
        <br>
        ${card('Moderation history', 'Successful admin actions', commandTable(d.actions))}`
    }
  }

  VIEWS.server = async view => {
    const d = await api('live')
    const s = d.server
    return () => {
      const rows = [
        ['Started', date(s.startedAt)], ['Uptime', dur(s.uptimeSec * 1000)], ['Storage', esc(s.storage)],
        ['Tick rate', `${s.tps} TPS`], ['Current tick', fmt(s.tick)], ['Arena version', esc(s.arenaVersion)],
        ['Map revision', esc(s.mapRevision)], ['Next map rotation', dur(s.nextRotationSec * 1000)],
      ]
      view.innerHTML = `
        <div class="grid g4">
          ${kpi('server', 'green', dur(s.uptimeSec * 1000), 'Uptime')}
          ${kpi('live', 'cyan', fmt(s.connections), 'Connections', `${s.detached} reconnecting`)}
          ${kpi('combat', 'rose', fmt(s.arrows + s.pearls), 'Projectiles', `${s.arrows} arrows, ${s.pearls} pearls`)}
          ${kpi('overview', 'amber', fmt(s.placedBlocks), 'Placed blocks', `${s.plates} pressure plates`)}
        </div>
        ${card('Server details', 'Refreshes every 5 seconds', `<dl class="kv">${rows.map(r => `<dt>${r[0]}</dt><dd>${r[1]}</dd>`).join('')}</dl>`)}`
    }
  }

  function route() {
    const [page, ...rest] = location.hash.slice(1).split('/')
    return VIEWS[page] ? { page, arg: decodeURIComponent(rest.join('/')) } : { page: 'overview', arg: '' }
  }

  async function render(silent = false) {
    if (!signedIn) return
    clearTimeout(timer)
    const id = ++renderId
    const { page, arg } = route()
    const view = $('#view')
    const label = PAGES.flatMap(g => g[1]).find(p => p[0] === page)?.[1] || 'Player'
    $$('#nav a').forEach(a => a.classList.toggle('active', a.dataset.page === (page === 'player' ? 'players' : page)))
    $('#range').classList.toggle('hidden', !RANGED.includes(page) && page !== 'combat')
    $('#live-dot').classList.toggle('hidden', !AUTO[page])
    if (!silent) {
      $('#title').textContent = label
      view.innerHTML = '<div class="loading"><div class="spinner"></div>Loading</div>'
    }
    try {
      const paint = await VIEWS[page](view, { arg, silent })
      if (id !== renderId) return
      const scroll = scrollY
      if (silent) view.style.minHeight = view.offsetHeight + 'px'
      charts.forEach(c => c.destroy())
      charts = []
      view.classList.remove('fade')
      paint()
      view.style.minHeight = ''
      if (silent) scrollTo(0, scroll)
      else { void view.offsetWidth; view.classList.add('fade') }
      $('#subtitle').textContent = `Updated ${new Date().toLocaleTimeString()}`
    } catch (e) {
      if (id !== renderId) return
      if (silent) toast(e.message)
      else view.innerHTML = `<div class="card">${empty(e.message)}</div>`
    }
    if (AUTO[page] && signedIn) timer = setTimeout(() => render(true), AUTO[page])
  }

  function showLogin(message = '') {
    signedIn = false
    clearTimeout(timer)
    $('#app').classList.add('hidden')
    $('#login').classList.remove('hidden')
    $('#login-msg').textContent = message
  }

  async function showApp() {
    const me = await api('me')
    signedIn = true
    $('#whoami').textContent = me.email
    $('#tzlabel').textContent = Intl.DateTimeFormat().resolvedOptions().timeZone
    $('#nav').innerHTML = PAGES.map(([group, items]) => `<div class="nav-title">${group}</div>${items.map(([id, name]) => `<a href="#${id}" data-page="${id}">${icon(ICONS[id])}${name}</a>`).join('')}`).join('')
    $('#login').classList.add('hidden')
    $('#app').classList.remove('hidden')
    render()
  }

  let google = null
  async function loadGoogle() {
    const sdk = 'https://www.gstatic.com/firebasejs/11.10.0/'
    const [app, auth] = await Promise.all([import(sdk + 'firebase-app.js'), import(sdk + 'firebase-auth.js')])
    google = { auth, instance: auth.getAuth(app.initializeApp(firebaseConfig)) }
  }

  const googleButton = $('#google-login')
  googleButton.disabled = true

  function prepareGoogle() {
    loadGoogle().then(() => { googleButton.disabled = false }).catch(() => {
      $('#login-msg').textContent = 'Could not load Google sign-in. Retrying...'
      setTimeout(prepareGoogle, 3000)
    })
  }

  googleButton.onclick = async () => {
    if (!google) return
    $('#login-msg').textContent = ''
    googleButton.disabled = true
    try {
      const provider = new google.auth.GoogleAuthProvider()
      provider.setCustomParameters({ prompt: 'select_account' })
      const result = await google.auth.signInWithPopup(google.instance, provider)
      await api('login', {}, { idToken: await result.user.getIdToken() })
      google.auth.signOut(google.instance).catch(() => {})
      await showApp()
    } catch (e) {
      if (e.code === 'auth/popup-closed-by-user') return
      $('#login-msg').textContent = e.code === 'auth/unauthorized-domain' ? 'Add this domain in Firebase Authentication > Settings > Authorized domains.' : e.message
    } finally {
      googleButton.disabled = false
    }
  }
  const passwordLogin = async () => {
    try {
      await api('login', {}, { password: $('#password').value })
      $('#password').value = ''
      await showApp()
    } catch (e) {
      $('#login-msg').textContent = e.message
    }
  }
  $('#password-login').onclick = passwordLogin
  $('#password').onkeydown = e => { if (e.key === 'Enter') passwordLogin() }
  $('#logout').onclick = async () => {
    await api('logout', {}, {}).catch(() => {})
    showLogin()
  }
  $('#refresh').onclick = () => render()
  $('#menu').onclick = e => { e.stopPropagation(); $('#sidebar').classList.toggle('open') }
  $$('#range button').forEach(b => b.onclick = () => {
    days = Number(b.dataset.days)
    $$('#range button').forEach(x => x.classList.toggle('on', x === b))
    render()
  })
  document.addEventListener('click', e => {
    const button = e.target.closest('[data-copy]')
    if (button) {
      e.stopPropagation()
      navigator.clipboard?.writeText(button.dataset.copy).then(() => toast('Copied'))
    }
    if (!e.target.closest('#sidebar') || e.target.closest('#nav a')) $('#sidebar').classList.remove('open')
  })
  addEventListener('hashchange', () => { scrollTo(0, 0); render() })

  if (window.Chart) {
    Chart.defaults.color = '#8f9bb8'
    Chart.defaults.font.family = getComputedStyle(document.documentElement).fontFamily
  }

  ;(async () => {
    try {
      const config = await api('config')
      firebaseConfig = config.firebase
      $('#password-box').classList.toggle('hidden', !config.passwordLogin)
      prepareGoogle()
      await showApp().catch(e => showLogin(e.status === 401 ? '' : e.message))
    } catch (e) {
      showLogin(e.message)
    }
  })()
})()
