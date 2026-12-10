// Local development only. The Rust server captures stdout through a private pipe.
// Use the same Firebase CLI account as this project's setup.
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const windows = process.platform === 'win32'
const root = execFileSync(windows ? 'cmd.exe' : 'npm', windows
  ? ['/d', '/c', 'npm.cmd root --global']
  : ['root', '--global'], { encoding: 'utf8', windowsHide: true }).trim()
const lib = path.join(root, 'firebase-tools', 'lib')
const auth = require(path.join(lib, 'auth.js'))
const api = require(path.join(lib, 'apiv2.js'))
const account = auth.getAllAccounts().find(entry => entry.user.email === 'dcjoshfx@gmail.com')
if (!account || process.stdout.isTTY) process.exit(1)
auth.setActiveAccount({}, account)
api.getAccessToken().then(token => process.stdout.write(token)).catch(() => { process.exitCode = 1 })
