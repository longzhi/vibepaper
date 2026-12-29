// 在 Chromium 里把八步走一遍。Kindle 的盘用浏览器自己的 OPFS 代替（同一套接口），USB 是假的。
//   python3 web/test/fixtures.py <新目录> && web/build.sh <新目录>/in && node web/test/run.cjs <新目录> [截图的目录]
const { chromium } = require('playwright');
const http = require('http'), fs = require('fs'), path = require('path'), crypto = require('crypto');
const pub = path.join(__dirname, '../public'), dl = path.join(process.argv[2], 'dl'), shots = process.argv[3];
const assert = require('assert');
const sha = (f) => crypto.createHash('sha256').update(fs.readFileSync(path.join(dl, f))).digest('hex');

// 安全头照 _headers 给，和 Cloudflare 上一样。
const heads = Object.fromEntries(fs.readFileSync(path.join(pub, '_headers'), 'utf8').split('\n').slice(1, 5).map((l) => { const i = l.indexOf(':'); return [l.slice(0, i).trim(), l.slice(i + 1).trim()]; }));
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.json': 'application/json' };
let published = true, corrupt = false;
const server = http.createServer((q, r) => {
  const f = path.join(pub, q.url === '/' ? 'index.html' : decodeURIComponent(q.url));
  if (!fs.existsSync(f) || (!published && q.url.startsWith('/images/'))) return r.writeHead(404).end();
  let b = fs.readFileSync(f);
  if (q.url === '/files.js') { let s = b.toString(); for (const n of fs.readdirSync(dl)) s = s.replace(new RegExp(`(name: '${n.replace(/\./g, '\\.')}', sha256: ')[0-9a-f]+`), `$1${sha(n)}`); b = Buffer.from(s); }
  if (corrupt && q.url.includes('vp-a-boot')) { b = Buffer.from(b); b[9] ^= 1; }
  r.writeHead(200, { ...heads, 'Content-Type': types[path.extname(f)] || 'application/octet-stream' }).end(b);
});

(async () => {
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const url = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch();
  const bad = [];
  async function open(serial, opt = {}) {
    const ctx = await browser.newContext({ locale: opt.locale || 'zh-CN', viewport: opt.viewport || { width: 1100, height: 900 }, deviceScaleFactor: 2 });
    const page = await ctx.newPage(); page.setDefaultTimeout(15000);
    page.on('pageerror', (e) => bad.push('pageerror ' + e));
    page.on('console', (m) => { if (/Content Security|Refused/.test(m.text())) bad.push(m.text()); });
    await page.addInitScript((serial) => {
      window.showDirectoryPicker = () => navigator.storage.getDirectory();
      navigator.usb.requestDevice = async () => ({ serialNumber: serial });
    }, serial);
    await page.goto(url);
    return page;
  }
  const click = (page, t) => page.getByRole('button', { name: t, exact: true }).click();
  const title = (page, t) => page.locator('li.now h2', { hasText: t }).waitFor({ timeout: 20000 });
  const shot = (page, n) => shots && page.screenshot({ path: path.join(shots, n + '.png'), fullPage: true });
  const disk = (page, job, arg) => page.evaluate(`(async (arg) => { const root = await navigator.storage.getDirectory();
    const at = async (p, create) => { const a = p.split('/'), n = a.pop(); let d = root; for (const x of a) d = await d.getDirectoryHandle(x, { create }); return [d, n]; };
    const mk = async (p, t = '') => { const [d, n] = await at(p, true); const w = await (await d.getFileHandle(n, { create: true })).createWritable(); await w.write(t); await w.close(); };
    const rm = async (p) => { const [d, n] = await at(p); await d.removeEntry(n, { recursive: true }); };
    const ls = async (d = root, pre = '') => { const o = []; for await (const [n, h] of d.entries()) h.kind === 'file' ? o.push(pre + n) : o.push(...await ls(h, pre + n + '/')); return o.sort(); };
    const sum = async (p) => { const [d, n] = await at(p); const b = await (await (await d.getFileHandle(n)).getFile()).arrayBuffer(); return [...new Uint8Array(await crypto.subtle.digest('SHA-256', b))].map((x) => x.toString(16).padStart(2, '0')).join(''); };
    return (${job})({ mk, rm, ls, sum }, arg); })(${JSON.stringify(arg ?? null)})`);
  const choose = async (page, f) => { await page.locator('.need', { hasText: f }).locator('input[type=file]').setInputFiles(path.join(dl, f)); await page.locator('.need', { hasText: f }).getByText('校验和对了').waitFor(); };
  const ok = (t) => console.log('过：' + t);

  // 别的型号：停在第一步，没有往下的按钮。
  for (const [serial, say] of [['B0D4000000000000', 'Paperwhite 2'], ['B01B000000000000', '3G'], ['G090G10000000000', '不是 Paperwhite 第一代'], ['9024000000000000', '不能装']]) {
    const page = await open(serial); await click(page, '认一下我的 Kindle');
    await page.getByText(say).first().waitFor();
    assert.equal(await page.getByRole('button', { name: '下一步' }).count(), 0);
    if (serial.startsWith('B0D4')) await shot(page, '2-别的型号');
    await page.reload(); assert.equal(await page.getByRole('button', { name: '下一步' }).count(), 0);
    await page.context().close();
  }
  ok('别的型号不往下走，刷新也不行');

  let page = await open(''); await click(page, '认一下我的 Kindle');
  await page.getByText('这个设备没有报序列号').waitFor(); await page.getByLabel('序列号前四位').fill('b024'); await click(page, '看型号');
  await page.getByText('Paperwhite 1 (Wi‑Fi)').first().waitFor(); ok('读不到序列号时能自己填'); await page.context().close();

  page = await open('B024000000000000'); await shot(page, '1-开头');
  await click(page, '认一下我的 Kindle');
  const next = page.getByRole('button', { name: '下一步' }); assert(await next.isDisabled());
  for (const c of await page.getByRole('checkbox').all()) await c.check();
  assert(!JSON.stringify(await page.evaluate(() => ({ ...sessionStorage, ...localStorage }))).includes('0000000'), '存了序列号');
  await next.click(); await title(page, '选 Kindle 的盘');
  await click(page, '选盘'); await page.getByText('这不是 Kindle 的盘').waitFor(); ok('选错盘会说');
  await disk(page, "async (d) => { await d.mk('documents/x'); await d.mk('system/x'); await d.mk('other.bin'); }");
  await click(page, '选盘'); await title(page, '5.3.3');

  await page.locator('input[type=file]').setInputFiles(path.join(dl, 'Update_hotfix_universal.bin'));
  await page.getByText('不一样').waitFor(); ok('文件不对不收'); await shot(page, '3-文件不对');
  await choose(page, 'update_kindle_5.3.3.bin'); await click(page, '把 5.3.3 写到 Kindle');
  await page.getByText('有别的升级包').waitFor(); ok('根目录有别的升级包时不写');
  await disk(page, "(d) => d.rm('other.bin')"); await click(page, '把 5.3.3 写到 Kindle');
  await page.getByText('等 2 分钟').waitFor(); await shot(page, '4-固件');
  assert.equal(await disk(page, "(d) => d.sum('update_kindle_5.3.3.bin')"), sha('update_kindle_5.3.3.bin'));
  await disk(page, "(d) => d.rm('update_kindle_5.3.3.bin')"); await click(page, '是 5.3.3，已经插回来');

  await title(page, '越狱'); await choose(page, 'kindle-jailbreak-1.16.N-r19426.tar.xz'); await click(page, '把越狱的文件写到 Kindle');
  await page.getByText('**** JAILBREAK').waitFor();
  let ls = await disk(page, '(d) => d.ls()');
  for (const f of ['a.sh', 'jb.sh', 'stored', 'Update_jb_$(cd mnt && cd us && sh jb.sh).bin']) assert(ls.includes(f), f);
  await click(page, '做完了，已经插回来'); await page.getByRole('button', { name: '把越狱的文件写到 Kindle' }).waitFor(); ok('Kindle 上没做的话留在这一步');
  await click(page, '把越狱的文件写到 Kindle'); await page.getByText('**** JAILBREAK').waitFor(); await disk(page, "(d) => d.mk('mkk/bridge.sh')"); await click(page, '做完了，已经插回来');

  await title(page, 'hotfix'); await choose(page, 'Update_hotfix_universal.bin'); await click(page, '把 hotfix 写到 Kindle');
  await page.getByText('等它装完').waitFor(); ls = await disk(page, '(d) => d.ls()'); assert(!ls.some((f) => f.startsWith('Update_jb')));
  await disk(page, "async (d) => { await d.rm('Update_hotfix_universal.bin'); await d.mk('libkh/x'); }"); await click(page, '做完了，已经插回来');

  await title(page, 'USBNetwork'); await choose(page, 'kual-mrinstaller-1.7.N-r19303.tar.xz'); await choose(page, 'kindle-usbnet-0.22.N-r19297.tar.xz');
  await click(page, '把两个包写到 Kindle'); await page.getByText(';log mrpi').waitFor(); ls = await disk(page, '(d) => d.ls()');
  assert(ls.includes('mrpackages/Update_usbnet_0.22.N_install_touch_pw.bin') && ls.includes('extensions/MRInstaller/' + 'd'.repeat(90) + '/libotautils') && !ls.includes('ChangeLog') && !ls.some((f) => f.includes('k3')));
  ok('三种压缩包都解对了');
  await disk(page, "(d) => d.mk('usbnet/bin/usbnetwork')"); await click(page, '做完了，已经插回来');

  await title(page, '装 VibePaper'); await page.getByText('9.9.9').waitFor(); await shot(page, '5-装');
  corrupt = true; await click(page, '写到 Kindle'); await page.getByText('checksum').waitFor(); corrupt = false;
  ls = await disk(page, '(d) => d.ls()'); assert(ls.includes('vp/STAY') && !ls.includes('usbnet/bin/emergency.sh')); ok('下载坏了就停，Kindle 不会跳');
  await click(page, '写到 Kindle'); await title(page, '第一次开机'); await shot(page, '6-开机');
  const m = JSON.parse(fs.readFileSync(path.join(pub, 'images/manifest.json')));
  for (const f of m.files) assert.equal(await disk(page, '(d, p) => d.sum(p)', f.to), f.sha256, f.to);
  ls = await disk(page, '(d) => d.ls()'); assert(!ls.includes('vp/STAY') && !ls.some((f) => /crswap|\._/.test(f))); ok('十个文件都在盘上，内容都对');

  await disk(page, "(d) => d.mk('vp/auto.log', '== 1\\nqing: FW-WIFI old\\n== 2\\nqing: FW-WAVEFORM 找到 0 个\\n')");
  await click(page, '没进去，插回来看记录'); await page.getByText('波形文件，或者不止一个').waitFor(); await shot(page, '7-没起来'); ok('读得懂 Kindle 留的记录');
  await disk(page, "(d) => d.mk('vp/boot.env', 'BOOT_a_LEFT=\"0\"')"); await click(page, '重新写一遍'); await click(page, '看到 VibePaper 了');
  assert.equal(await disk(page, "(d) => d.sum('vp/boot.env')"), m.files.find((f) => f.to === 'vp/boot.env').sha256); ok('能重写一遍，次数改回三'); await page.waitForFunction(() => document.querySelectorAll('li.past').length === 8);
  await disk(page, "(d) => d.mk('vp/state.img', 'mine')");
  await click(page, '不再自己进 VibePaper'); await page.getByText('拿掉了').waitFor();
  ls = await disk(page, '(d) => d.ls()'); assert(!ls.includes('usbnet/bin/emergency.sh') && ls.includes('vp/state.img')); ok('拿得掉，数据留着');

  published = false; page = await open('B024000000000000', { locale: 'en-US', viewport: { width: 390, height: 844 } });
  await page.getByText('Install VibePaper on a Kindle').first().waitFor(); await shot(page, '8-英文窄屏');
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), '窄屏横向溢出'); ok('英文，窄屏不溢出');
  assert.deepEqual(bad, []); ok('没有脚本错误，没有被安全头拦');
  await browser.close(); server.close();
})().catch((e) => { console.error(e); process.exit(1); });
