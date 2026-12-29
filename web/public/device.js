// 认型号，看盘上装到了哪一步。这个文件只判断，不写盘。

// 序列号的第 3、4 位是型号代码（取自 NiLuJe/KindleTool 的 kindle_tool.h）。只有 24 在真机上验过。
const PW1_3G = ['1B', '1C', '1D', '1F', '20'];
const PW2 = ['D4', '5A', 'D5', 'D6', 'D7', 'D8', 'F2', '17', '60', 'F4', 'F9', '62', '61', '5F'];
const TOUCH = ['0F', '10', '11', '12'];
const K4 = ['0E', '23'];

/** 只留型号，不留序列号。传整个序列号或者前四位都行。 */
export function modelOf(serial) {
  const s = (serial || '').toUpperCase().replace(/[^0-9A-Z]/g, '');
  if (s.length < 4) return null;
  // 2015 年以后的机器是 G 开头，代码在第 4 到 6 位。它们都不是第一代。
  if (!/^[B9]0/.test(s)) return { code: s.slice(0, 1) === 'G' ? s.slice(3, 6) : s.slice(0, 4), name: null, ok: false };
  const code = s.slice(2, 4);
  if (code === '24') return { code, name: 'Kindle Paperwhite 1 (Wi‑Fi)', ok: s[0] === 'B' };
  if (PW1_3G.includes(code)) return { code, name: 'Kindle Paperwhite 1 (3G)', ok: false, near: true };
  if (PW2.includes(code)) return { code, name: 'Kindle Paperwhite 2', ok: false };
  if (TOUCH.includes(code)) return { code, name: 'Kindle Touch', ok: false };
  if (K4.includes(code)) return { code, name: 'Kindle 4', ok: false };
  return { code, name: null, ok: false };
}

async function has(dir, path) {
  const parts = path.split('/');
  const last = parts.pop();
  try {
    for (const p of parts) dir = await dir.getDirectoryHandle(p);
    for await (const name of dir.keys()) if (name.toLowerCase() === last.toLowerCase()) return true;
  } catch (e) { if (e.name !== 'NotFoundError' && e.name !== 'TypeMismatchError') throw e; }
  return false;
}

export async function readText(dir, path) {
  const parts = path.split('/');
  const last = parts.pop();
  try {
    for (const p of parts) dir = await dir.getDirectoryHandle(p);
    return await (await (await dir.getFileHandle(last)).getFile()).text();
  } catch (e) { if (e.name === 'NotFoundError') return null; throw e; }
}

/** 看盘。每次插回来都重新看，网页不靠自己记到了哪一步。 */
export async function readDrive(root) {
  if (!(await has(root, 'documents')) || !(await has(root, 'system'))) return { kindle: false };
  const bins = [];
  for await (const [name, h] of root.entries()) if (h.kind === 'file' && /\.bin$/i.test(name)) bins.push(name);
  const log = await readText(root, 'vp/auto.log');
  // 只看最后一次开机那一段。
  const last = log ? log.slice(Math.max(0, log.lastIndexOf('== '))) : null;
  return {
    kindle: true, bins,
    jailbreak: (await has(root, 'mkk')) || (await has(root, 'rp')),
    hotfix: await has(root, 'libkh'),
    mrpi: await has(root, 'extensions/MRInstaller'),
    usbnet: await has(root, 'usbnet/bin'),
    hook: await has(root, 'usbnet/bin/emergency.sh'),
    stay: await has(root, 'vp/STAY'),
    files: await has(root, 'vp/boot.env'),
    firmware: await has(root, 'vp/fw.cpio'),
    log: last, code: last ? (last.match(/FW-[A-Z]+/) || [null])[0] : null,
  };
}
