import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

function isCodePath(relative) {
  const normalized = relative.replace(/\\/g, '/');
  if (!normalized || normalized.startsWith('..') || path.isAbsolute(relative)) return false;
  if (normalized.startsWith('docs/') || normalized.startsWith('.claude/')) return false;
  const base = path.posix.basename(normalized);
  if (base.toLowerCase() === 'cargo.lock' || base === 'build.rs') return true;
  return /\.(rs|toml)$/i.test(normalized);
}

function git(args, root) {
  const result = spawnSync('git', args, { cwd: root, encoding: 'utf8', windowsHide: true });
  if (result.error || result.status !== 0) return null;
  return result.stdout;
}

function fileHash(file) {
  try {
    return createHash('sha256').update(readFileSync(file)).digest('hex');
  } catch {
    return 'missing';
  }
}

/** 基于 HEAD 与改动代码文件内容生成指纹；无 git 仓库时返回 null。 */
export function codeSignature(root) {
  const headResult = git(['rev-parse', 'HEAD'], root);
  if (headResult === null) return null;
  const status = git(['status', '--porcelain=v1', '-z', '--untracked-files=all'], root) ?? '';
  const entries = [];
  const parts = status.split('\0');
  for (let i = 0; i < parts.length; i++) {
    const record = parts[i];
    if (record.length < 4) continue;
    const code = record.slice(0, 2);
    const file = record.slice(3);
    if (code.includes('R') || code.includes('C')) i++;
    if (!isCodePath(file)) continue;
    entries.push(`${file}:${fileHash(path.join(root, file))}`);
  }
  entries.sort();
  const hash = createHash('sha256')
    .update(headResult.trim())
    .update('\n')
    .update(entries.join('\n'))
    .digest('hex');
  return { signature: hash, dirty: entries.length > 0 };
}

export function createReloadHook({
  root = ROOT,
  run = args => spawn(process.execPath, args, {
    cwd: root, stdio: 'ignore', windowsHide: true, timeout: 30000,
  }),
} = {}) {
  const driver = path.join(root, '.claude/skills/run-rsenv/driver.mjs');
  const stateFile = path.join(root, 'target', 'rsenv-reload-signature.txt');

  return function handle(payload) {
    // 子代理不影响主会话；只在主会话结束时按代码变更触发。
    if (!payload.session_id || payload.agent_id || payload.hook_event_name !== 'Stop') return;
    const state = codeSignature(root);
    if (!state) return;
    let last = null;
    try {
      last = readFileSync(stateFile, 'utf8');
    } catch {
      // 首次记录
    }
    mkdirSync(path.dirname(stateFile), { recursive: true });
    writeFileSync(stateFile, state.signature);
    if (last === state.signature) return;
    if (last === null && !state.dirty) return;

    // 只触发重载，不冷启动、不等待结果。
    const child = run([driver, 'send', 'r']);
    child.once('error', error => console.error(error.stack || error));
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const payload = JSON.parse(readFileSync(0, 'utf8').replace(/^\uFEFF/, ''));
    createReloadHook()(payload);
  } catch (error) {
    console.error(error.stack || error);
    process.exitCode = 1;
  }
}
