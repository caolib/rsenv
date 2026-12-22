#!/usr/bin/env node
/**
 * rsenv 运行管理：通过 Herdr Core（hc）托管 scripts/dev.mjs。
 * 用法见同目录 SKILL.md；不依赖第三方 Node 包。
 */

import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { stripVTControlCharacters } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const NAME = 'rsenv';
const TRIGGER = path.join(ROOT, 'target', 'rsenv-dev.trigger');
const READY = '[dev] 就绪';
const FAILED = '[dev] 编译失败';

function outputLines(text) {
  return stripVTControlCharacters(text).replace(/\r/g, '').split('\n').filter(line => line.trim());
}

// 只检查本次按键新增的输出，避免旧日志里的“就绪”误判。
function newOutput(before, after) {
  const oldLines = outputLines(before);
  const lines = outputLines(after);
  let prefix = 0;
  while (prefix < Math.min(oldLines.length, lines.length) && oldLines[prefix] === lines[prefix]) prefix++;
  for (let n = Math.min(oldLines.length, lines.length); n > 0; n--) {
    if (oldLines.slice(-n).join('\n') === lines.slice(0, n).join('\n')) {
      return lines.slice(Math.max(n, prefix)).join('\n');
    }
  }
  return lines.slice(prefix).join('\n');
}

export function createDriver({
  invoke = args => spawnSync('hc', args, { encoding: 'utf8', windowsHide: true }),
  invokeApp = args => spawnSync('herdr-app', args, { encoding: 'utf8', windowsHide: true }),
  root = ROOT,
  output = console,
} = {}) {
  const normalize = value => path.resolve(value).replace(/\\/g, '/').toLowerCase();
  const project = normalize(root);

  function hc(args) {
    const result = invoke([args[0], '--json', ...args.slice(1)]);
    if (result.error) throw result.error;
    let data;
    try {
      data = JSON.parse(result.stdout || '');
    } catch {
      throw new Error(result.stderr || result.stdout || `hc ${args[0]} 未返回 JSON（退出码 ${result.status}）`);
    }
    if (data?.error || result.status !== 0) {
      throw new Error(data?.error?.message || result.stderr || JSON.stringify(data));
    }
    return data;
  }

  function workspace() {
    try {
      const result = invokeApp(['ls']);
      if (result.error || result.status !== 0) return null;
      const data = JSON.parse(result.stdout || '');
      const matches = (data.spaces || []).filter(space => space.machine == null && space.name?.toLowerCase() === NAME);
      const selected = matches.find(space => space.active) || matches[0];
      return typeof selected?.id === 'string' ? selected.id : null;
    } catch {
      return null;
    }
  }

  function terminal() {
    const list = hc(['ls', '--all', '--label', `rsenv.project=${project}`, '--label', 'rsenv.role=run']);
    if (!Array.isArray(list.terminals)) throw new Error('hc ls 返回的 terminals 不是列表');
    const owned = list.terminals.filter(t => /^t[0-9a-z]+$/i.test(t.address) && normalize(t.cwd) === project);
    const live = owned.filter(t => t.state === 'live');
    if (live.length > 1) throw new Error('找到多个 rsenv 运行终端，请先检查 hc ls，避免控制错误进程');
    const selected = live[0] || owned.at(-1);
    return selected ? hc(['get', selected.address]) : null;
  }

  function isDev(t) {
    return t?.state === 'live' && Array.isArray(t.argv) &&
      t.argv.some(arg => /dev\.mjs/i.test(arg));
  }

  function readText(t, lines = 200) {
    const data = hc(['read', t.address, '--lines', String(lines)]);
    if (typeof data.text !== 'string') throw new Error('hc read 未返回终端文本');
    return data.text;
  }

  function show(text, lines = 20) {
    output.log(outputLines(text).slice(-lines).join('\n') || '(空)');
  }

  async function waitReady(t, seconds = 300) {
    const deadline = Date.now() + seconds * 1000;
    while (Date.now() < deadline) {
      const current = hc(['get', t.address]);
      const text = readText(current, 200);
      if (text.includes(FAILED)) throw new Error('rsenv 编译失败；请查看 log 排查');
      if (text.includes(READY)) return current;
      if (current.state === 'finished') throw new Error('rsenv 运行终端已退出；请查看 log 排查');
      await delay(300);
    }
    throw new Error('等待 rsenv 编译就绪超时；编译可能仍在后台继续，请勿重复启动');
  }

  function has() {
    const alive = isDev(terminal());
    output.log(alive ? 'ALIVE' : 'DEAD');
    return alive ? 0 : 1;
  }

  function status() {
    const t = terminal();
    const alive = isDev(t);
    output.log(`${alive ? 'ALIVE' : 'DEAD'} — Herdr 终端 "${NAME}"${t ? ` (${t.address}, ${t.state})` : ' 不存在'}`);
    if (t) show(readText(t, 60), 25);
    return alive ? 0 : 1;
  }

  function log(n) {
    if (!Number.isSafeInteger(n) || n < 1) throw new Error('log 行数必须为正整数');
    const t = terminal();
    if (!t) {
      output.error('DEAD — 没有 rsenv 运行日志');
      return 1;
    }
    show(readText(t, n), n);
    return 0;
  }

  async function start(opts) {
    const existing = terminal();
    if (existing?.state === 'live') {
      if (!isDev(existing)) throw new Error('rsenv 终端已不是 dev 运行器；先 stop --yes，再冷启动');
      output.log(`复用 Herdr 终端 ${existing.address}。`);
      if (opts.wait) {
        await waitReady(existing);
        output.log('✓ rsenv 就绪。');
      }
      return 0;
    }
    const labels = [
      '--label', `rsenv.project=${project}`,
      '--label', 'rsenv.role=run',
    ];
    const spaceId = workspace();
    if (spaceId) labels.push('--label', `herdr.space=${spaceId}`);
    const command = ['cmd.exe', '/d', '/s', '/c', 'node scripts/dev.mjs'];
    output.log(`创建 Herdr 终端 "${NAME}"：node scripts/dev.mjs`);
    const t = hc([
      'run', '--bg', '--outlive-parent', '--no-notify', '--name', NAME, '--cwd', root,
      ...labels,
      '--', ...command,
    ]);
    if (typeof t.address !== 'string') throw new Error('hc run 未返回终端地址');
    if (!opts.wait) {
      output.log(`已后台启动 (${t.address})。查看进度: node .claude/skills/run-rsenv/driver.mjs log 40`);
      return 0;
    }
    await waitReady(t);
    output.log('✓ rsenv 就绪。');
    return 0;
  }

  async function reload(opts) {
    const t = terminal();
    if (!isDev(t)) {
      output.error('DEAD — 没有可控制的 rsenv 运行器。');
      return 1;
    }
    if (!opts.yes) {
      output.log(`将发送 R 重新编译并重启，未传 --yes，已跳过。`);
      return 0;
    }
    const before = readText(t, 200);
    trigger('reload');
    const deadline = Date.now() + 180 * 1000;
    while (Date.now() < deadline) {
      const current = hc(['get', t.address]);
      if (current.state === 'finished') {
        output.error('rsenv 运行终端已退出；请查看 status / log。');
        return 1;
      }
      const fresh = newOutput(before, readText(current, 200));
      if (fresh.includes(FAILED)) {
        show(fresh, 40);
        output.error('⚠ 编译失败，应用未重启。');
        return 2;
      }
      if (fresh.includes(READY)) {
        show(fresh, 20);
        output.log('✓ 重启完成。');
        return 0;
      }
      await delay(250);
    }
    output.error('已发送 R，但未确认重启完成；请查看 status / log，不要直接重复发送。');
    return 1;
  }

  async function stop(opts) {
    const t = terminal();
    if (!t) {
      output.log('rsenv 终端不存在，无需停止。');
      return 0;
    }
    if (!opts.yes) {
      output.log(`将停止并清理 rsenv 终端 ${t.address}，未传 --yes，已跳过。`);
      return 0;
    }
    if (t.state === 'live') {
      trigger('quit');
      for (let i = 0; i < 60; i++) {
        if (hc(['get', t.address]).state !== 'live') break;
        await delay(250);
      }
      if (hc(['get', t.address]).state === 'live') {
        hc(['kill', t.address]);
        for (let i = 0; i < 60; i++) {
          if (hc(['get', t.address]).state !== 'live') break;
          await delay(250);
        }
      }
      spawnSync('taskkill', ['/F', '/IM', 'rsenv.exe'], { stdio: 'ignore', windowsHide: true });
    }
    if (hc(['get', t.address]).state !== 'finished') throw new Error('终端尚未退出，未清理记录');
    hc(['rm', t.address]);
    output.log(`已停止并清理 rsenv 终端 ${t.address}。`);
    return 0;
  }

  function trigger(cmd) {
    mkdirSync(path.dirname(TRIGGER), { recursive: true });
    writeFileSync(TRIGGER, JSON.stringify({ cmd, id: `${Date.now()}-${Math.random()}` }));
  }

  function send(keys) {
    if (!keys.length) throw new Error('send 需要至少一个按键参数');
    const t = terminal();
    if (!isDev(t)) throw new Error('没有可控制的 rsenv 运行器');
    if (keys.some(key => !/^[rR]$/.test(key))) throw new Error('rsenv 只支持 send r 触发重载');
    trigger('reload');
    return 0;
  }

  return {
    async execute(argv) {
      try {
        const opts = { yes: argv.includes('--yes'), wait: argv.includes('--wait') };
        const [cmd, ...rest] = argv.filter(arg => !['--yes', '--wait', '--no-wait'].includes(arg));
        switch (cmd) {
          case 'has': return has();
          case 'status': return status();
          case 'log': return log(Number(rest[0] || '40'));
          case 'start': return await start(opts);
          case 'reload': return await reload(opts);
          case 'restart': return await reload(opts);
          case 'stop': return await stop(opts);
          case 'send': return send(rest);
          default: throw new Error('用法见 .claude/skills/run-rsenv/SKILL.md');
        }
      } catch (error) {
        output.error(error.message);
        return 2;
      }
    },
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = await createDriver().execute(process.argv.slice(2));
}
