#!/usr/bin/env node
/**
 * rsenv 开发运行器：编译并启动应用；收到重载触发或按 R 时重新编译并重启，按 Q 退出。
 * 由 Herdr 终端或 `./dev` 前景托管。
 */

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const EXE = path.join(ROOT, 'target', 'debug', 'rsenv.exe');
const TRIGGER = path.join(ROOT, 'target', 'rsenv-dev.trigger');

let child = null;
let quitting = false;
let pendingReload = false;

function say(message) {
  console.log(`[dev] ${message}`);
}

function readTrigger() {
  try {
    return readFileSync(TRIGGER, 'utf8');
  } catch {
    return '';
  }
}

function killRunning() {
  spawnSync('taskkill', ['/F', '/IM', 'rsenv.exe'], { stdio: 'ignore', windowsHide: true });
}

function stopChild() {
  if (child && child.exitCode === null) {
    try {
      child.kill();
    } catch {
      // 进程已退出
    }
  }
  child = null;
  killRunning();
}

function cycle() {
  stopChild();
  say('正在编译…');
  const built = spawnSync('cargo', ['build'], { cwd: ROOT, stdio: 'inherit', windowsHide: true });
  if (built.error || built.status !== 0) {
    say(`编译失败，修正后按 R 重试${built.error ? `：${built.error.message}` : ''}`);
    return;
  }
  if (!existsSync(EXE)) {
    say('未找到 target/debug/rsenv.exe，编译失败');
    return;
  }
  const proc = spawn(EXE, [], { cwd: ROOT, stdio: 'ignore', windowsHide: true });
  child = proc;
  proc.on('exit', code => {
    if (child === proc) {
      child = null;
      if (!quitting) say(`应用已退出（代码 ${code}），按 R 重新启动`);
    }
  });
  proc.on('error', error => {
    if (child === proc) {
      child = null;
      say(`启动失败：${error.message}`);
    }
  });
  say(`就绪，应用已启动 (PID ${proc.pid})`);
}

function bindKeys() {
  if (!process.stdin.isTTY) return;
  try {
    process.stdin.setRawMode(true);
    process.stdin.resume();
    process.stdin.on('data', data => {
      const text = data.toString();
      if (text.includes('\x03') || text.includes('q') || text.includes('Q')) quitting = true;
      if (text.includes('r') || text.includes('R')) pendingReload = true;
    });
  } catch {
    // 终端不支持原始输入时仍可通过 driver 触发重载
  }
}

async function main() {
  let last = readTrigger();
  say('按 R 重新编译并重启，按 Q 退出');
  cycle();
  bindKeys();
  while (!quitting) {
    await delay(120);
    const current = readTrigger();
    if (current !== last) {
      last = current;
      let cmd = 'reload';
      try {
        cmd = JSON.parse(current).cmd || 'reload';
      } catch {
        // 非 JSON 视为手动触发
      }
      if (cmd === 'quit') {
        quitting = true;
        break;
      }
      if (cmd === 'reload') {
        last = readTrigger();
        pendingReload = false;
        cycle();
      }
    } else if (pendingReload) {
      pendingReload = false;
      last = readTrigger();
      cycle();
    }
  }
  stopChild();
  say('已退出');
}

process.on('SIGINT', () => {
  quitting = true;
});
process.on('SIGTERM', () => {
  quitting = true;
});

main().catch(error => {
  console.error(error.stack || error);
  stopChild();
  process.exitCode = 1;
});
