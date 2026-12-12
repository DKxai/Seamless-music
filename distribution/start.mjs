// Optional entry point for Node-based Linux hosting panels. All app logic runs in Rust.
import { spawn } from 'node:child_process';
import { chmodSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('.', import.meta.url));
process.chdir(root);
if (process.platform !== 'linux' || process.arch !== 'x64') {
  throw new Error('This release requires Linux x86-64 with glibc 2.34 or newer.');
}
const executable = fileURLToPath(new URL('./seamless-music', import.meta.url));
chmodSync(executable, 0o755);
if (process.argv.includes('--check')) process.exit(0);
if (existsSync('.env')) {
  if (!process.loadEnvFile) throw new Error('Use Node 22+ for .env or use panel variables instead.');
  process.loadEnvFile('.env');
}
if (!process.env.APP_KEY || process.env.APP_KEY.trim().length < 24) {
  throw new Error('Set a private APP_KEY of at least 24 characters in the panel or .env.');
}
const child = spawn(executable, [], {
  stdio: 'inherit',
  env: {
    ...process.env,
    PORT: process.env.SERVER_PORT || process.env.PORT || '8080',
    HOST: process.env.HOST || '0.0.0.0',
  }
});
for (const signal of ['SIGTERM', 'SIGINT']) {
  process.once(signal, () => child.kill(signal));
}
child.on('error', error => {
  console.error('Cannot launch the Rust server.', error.message);
  process.exitCode = 1;
});
child.on('exit', (code, signal) => {
  process.exitCode = code ?? (signal === 'SIGTERM' ? 0 : 1);
});
