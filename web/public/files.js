// 核对、解包、写盘。

const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, '0')).join('');
export const sha256 = async (blob) => hex(await crypto.subtle.digest('SHA-256', await blob.arrayBuffer()));

// 用户自己下载的文件。校验和来自 docs/jailbreak.md，都在真机上用过。换版本时两处一起改。
export const THIRD = {
  firmware: { name: 'update_kindle_5.3.3.bin', sha256: 'bc1a869f0cd9cf33caa75b4b7434c1b08a875bdf1f6fb2692e6323fc0a7453d0', from: 'https://www.mobileread.com/forums/showthread.php?t=264432', site: 'Amazon / MobileRead' },
  jailbreak: { name: 'kindle-jailbreak-1.16.N-r19426.tar.xz', sha256: '7bad4e414fbe1b9a2bc3fd23b4dcb88fa625ddd506942c472efcb114f1428f68', from: 'https://www.mobileread.com/forums/showthread.php?t=225030', site: 'MobileRead, NiLuJe' },
  hotfix: { name: 'Update_hotfix_universal.bin', sha256: '94d5c05254b70c4905392515411f620168ac238db62c7dcbc48a1e31d5de6c59', from: 'https://github.com/KindleModding/Hotfix/releases', site: 'GitHub, 2.5.0' },
  mrpi: { name: 'kual-mrinstaller-1.7.N-r19303.tar.xz', sha256: '36b3c28a44ad1a91609cc82d2bb9836ad6d7125ba1f63596307bf93f17a9255e', from: 'https://www.mobileread.com/forums/showthread.php?t=225030', site: 'MobileRead, NiLuJe' },
  usbnet: { name: 'kindle-usbnet-0.22.N-r19297.tar.xz', sha256: 'cf971557d42cc0a6d7699f1c743108c681fa41e3d67ee5802a91932d130d4032', from: 'https://www.mobileread.com/forums/showthread.php?t=225030', site: 'MobileRead, NiLuJe' },
};

/** 路径里不许有 .. 和绝对路径：压缩包里的名字是别人写的。 */
export function safePath(p) {
  const parts = p.split('/').filter((x) => x && x !== '.');
  if (p.startsWith('/') || p.includes('\\') || parts.some((x) => x === '..' || x.includes(':'))) throw new Error('bad path in archive: ' + p);
  return parts.join('/');
}

/** 解 tar，出 [{path, data}]，只要普通文件。认 ustar 的前缀、GNU 的长名字、pax 的 path。 */
export function untar(buf) {
  const out = [], dec = new TextDecoder();
  const str = (o, n) => { const b = buf.subarray(o, o + n); const z = b.indexOf(0); return dec.decode(z < 0 ? b : b.subarray(0, z)); };
  let long = null;
  for (let o = 0; o + 512 <= buf.length;) {
    if (!buf[o]) break;
    const size = parseInt(str(o + 124, 12).trim() || '0', 8);
    if (!Number.isFinite(size) || o + 512 + size > buf.length) throw new Error('broken tar');
    const type = String.fromCharCode(buf[o + 156] || 48);
    const data = buf.subarray(o + 512, o + 512 + size);
    if (type === 'L') long = dec.decode(data).replace(/\0+$/, '');
    else if (type === 'x') { const m = dec.decode(data).match(/(?:^|\n)\d+ path=([^\n]*)\n/); if (m) long = m[1]; }
    else {
      const prefix = str(o + 257, 5) === 'ustar' && str(o + 257, 6) === 'ustar' ? str(o + 345, 155) : '';
      const path = long ?? (prefix ? prefix + '/' : '') + str(o, 100);
      long = null;
      if (type === '0' || type === '7') out.push({ path: safePath(path), data });
    }
    o += 512 + Math.ceil(size / 512) * 512;
  }
  return out;
}

export const unxz = async (blob) =>
  new Uint8Array(await new Response(new globalThis['xz-decompress'].XzReadableStream(blob.stream())).arrayBuffer());

/** 解 zip，照中央目录读。只认不压和 deflate 两种。 */
export async function unzip(buf) {
  const v = new DataView(buf.buffer, buf.byteOffset, buf.byteLength), dec = new TextDecoder(), out = [];
  let e = buf.length - 22;
  while (e >= 0 && v.getUint32(e, true) !== 0x06054b50) e--;
  if (e < 0) throw new Error('not a zip');
  let o = v.getUint32(e + 16, true);
  for (let n = v.getUint16(e + 10, true); n > 0; n--) {
    if (v.getUint32(o, true) !== 0x02014b50) throw new Error('broken zip');
    const method = v.getUint16(o + 10, true), csize = v.getUint32(o + 20, true), size = v.getUint32(o + 24, true);
    const nl = v.getUint16(o + 28, true), at = v.getUint32(o + 42, true);
    const name = dec.decode(buf.subarray(o + 46, o + 46 + nl));
    o += 46 + nl + v.getUint16(o + 30, true) + v.getUint16(o + 32, true);
    if (name.endsWith('/')) continue;
    const start = at + 30 + v.getUint16(at + 26, true) + v.getUint16(at + 28, true);
    let data = buf.subarray(start, start + csize);
    if (method === 8) data = new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer());
    else if (method !== 0) throw new Error('zip method ' + method);
    if (data.length !== size) throw new Error('broken zip: ' + name);
    out.push({ path: safePath(name), data });
  }
  return out;
}

async function open(root, path, create) {
  const parts = path.split('/'), last = parts.pop();
  let dir = root;
  for (const p of parts) dir = await dir.getDirectoryHandle(p, { create });
  return [dir, last];
}

export async function remove(root, path) {
  try { const [dir, name] = await open(root, path, false); await dir.removeEntry(name); } catch (e) { if (e.name !== 'NotFoundError') throw e; }
}

/** 写一个文件，读回来比大小和内容。blob 按 1 MB 一块写，好报进度。 */
export async function write(root, path, blob, onBytes = () => {}) {
  const [dir, name] = await open(root, path, true);
  const f = await dir.getFileHandle(name, { create: true });
  const w = await f.createWritable();
  try {
    for (let o = 0; o < blob.size; o += 1 << 20) { const b = blob.slice(o, o + (1 << 20)); await w.write(b); onBytes(b.size); }
    await w.close();
  } catch (e) { await w.abort().catch(() => {}); throw e; }
  const back = await f.getFile();
  if (back.size !== blob.size || (await sha256(back)) !== (await sha256(blob))) throw new Error('verify failed: ' + path);
  // macOS 在 FAT 盘上给下载的文件多写一个 ._ 开头的。根目录里多一个 ._xxx.bin 会让 Kindle 认错升级包。
  await dir.removeEntry('._' + name).catch(() => {});
}

/** 取安装文件：分块下载，拼起来核对，压过的解开。 */
export async function download(base, f, onBytes = () => {}) {
  const parts = [];
  for (const p of f.parts) {
    const r = await fetch(base + p);
    if (!r.ok) throw new Error(`HTTP ${r.status}: ${p}`);
    const b = await r.blob(); parts.push(b); onBytes(b.size);
  }
  let blob = new Blob(parts);
  if (f.gzip) blob = await new Response(blob.stream().pipeThrough(new DecompressionStream('gzip'))).blob();
  if (blob.size !== f.size || (await sha256(blob)) !== f.sha256) throw new Error('checksum: ' + f.to);
  return blob;
}
