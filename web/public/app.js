// VibePaper 的网页安装。一步一步来：每次插回 Kindle 都重新看盘，照盘上有什么定到了哪一步。
import { modelOf, readDrive } from './device.js';
import { THIRD, sha256, untar, unxz, unzip, write, remove, download } from './files.js';

let zh = (localStorage.getItem('lang') || navigator.language).startsWith('zh');
const T = (a, b) => (zh ? a : b);
const REPO = 'https://github.com/longzhi/vibepaper';

// 型号只记代码，存在这个标签页里。序列号不存、不发。
const S = { model: JSON.parse(sessionStorage.getItem('model') || 'null'), agreed: false, root: null, drive: null, fw: null,
  busy: null, error: null, files: {}, written: {}, manifest: undefined, done: false };

function el(tag, props = {}, ...kids) {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids.flat().filter((k) => k != null && k !== false));
  return e;
}
const p = (...k) => el('p', {}, ...k);
const code = (t) => el('code', { textContent: t });
const link = (href, t) => el('a', { href, textContent: t, target: '_blank', rel: 'noopener noreferrer' });
const list = (...items) => el('ol', { className: 'do' }, items.map((i) => el('li', {}, ...[i].flat())));
const btn = (t, onclick, main = true, disabled = false) => el('button', { type: 'button', textContent: t, onclick, className: main ? 'main' : '', disabled });
const row = (...k) => el('div', { className: 'row' }, ...k);
const note = (...k) => el('div', { className: 'note' }, ...k);

class Said extends Error { constructor(a, b) { super(b); this.a = a; this.b = b; } }
function explain(e) {
  if (e instanceof Said) return T(e.a, e.b);
  if (e.name === 'NotAllowedError') return T('浏览器没有得到写 Kindle 的许可。再选一次盘，点「允许」。', 'The browser may not write to the Kindle. Choose the drive again and select Allow.');
  if (e.name === 'NotFoundError' || e.name === 'NotReadableError' || e.name === 'InvalidStateError')
    return T('读不到 Kindle 的盘了。插好线，再选一次盘。', 'The Kindle drive is gone. Reconnect the cable and choose the drive again.');
  if (e.name === 'QuotaExceededError') return T('Kindle 的盘满了。要空出 150 MB。', 'The Kindle is full. Free up 150 MB.');
  return T('没做成：', 'This failed: ') + (e.message || e.name);
}
async function work(label, job) {
  if (S.busy) return;
  S.error = null; S.busy = { label, done: 0, total: 0 }; render();
  try { await job((done, total) => { S.busy.done += done; if (total) S.busy.total = total; tick(); }); }
  catch (e) { if (e.name !== 'AbortError') { S.error = explain(e); console.error(e); } }
  S.busy = null; render();
}
function tick() {
  const bar = document.querySelector('progress');
  if (bar && S.busy.total) { bar.max = S.busy.total; bar.value = Math.min(S.busy.done, S.busy.total); }
}

// ---- 盘 ----
async function pickDrive() {
  await work(T('在读盘', 'Reading the drive'), async () => {
    const root = await window.showDirectoryPicker({ id: 'kindle', mode: 'readwrite' });
    await look(root);
  });
}
async function look(root) {
  const d = await readDrive(root);
  if (!d.kindle) throw new Said('这不是 Kindle 的盘。Kindle 的盘里有 documents 和 system 两个文件夹。要选盘本身，不要选里面的文件夹。',
    'This is not a Kindle drive. A Kindle drive holds the folders documents and system. Choose the drive itself, not a folder in it.');
  S.root = root; S.drive = d;
}
const eject = () => T('在电脑上推出 Kindle，再拔线。', 'Eject the Kindle on your computer, then unplug it.');
function unplugged(key) { S.written[key] = true; }
const replug = (key) => row(btn(T('做完了，已经插回来', 'Done, and plugged back in'), async () => { S.written[key] = false; await pickDrive(); }));

async function noBins(except) {
  // 越狱的升级包是网页放的，可能还留在根目录里：网页拿掉它，不让人去删。
  for (const b of S.drive.bins.filter((x) => x.startsWith('Update_jb_'))) { await remove(S.root, b); S.drive.bins = S.drive.bins.filter((x) => x !== b); }
  const other = S.drive.bins.filter((b) => b !== except);
  if (other.length) throw new Said(`Kindle 根目录里有别的升级包：${other.join('、')}。先删掉它们，再点一次。`, `The Kindle root folder holds other update packages: ${other.join(', ')}. Delete them, then try again.`);
}

/** 要用户自己下载的一个文件。选了就核对，不对不收。 */
function need(key) {
  const f = THIRD[key], got = S.files[key];
  const take = (file) => file && work(T('在核对 ', 'Checking ') + f.name, async () => {
    if ((await sha256(file)) !== f.sha256) throw new Said(`${file.name} 和真机上验过的那一份不一样。要的是 ${f.name}。重新下载。`, `${file.name} is not the file that was tested. You need ${f.name}. Download it again.`);
    S.files[key] = file;
  });
  const input = el('input', { type: 'file', onchange: (e) => take(e.target.files[0]) });
  const box = el('div', { className: 'need' }, p(el('b', { textContent: f.name })),
    got ? p(T('校验和对了。', 'The checksum is correct.')) : row(el('label', { className: 'file' }, input, T('选下载好的文件', 'Choose the downloaded file')), link(f.from, T('去下载：', 'Download: ') + f.site)),
    el('details', {}, el('summary', { textContent: 'SHA-256' }), code(f.sha256)));
  box.ondragover = (e) => { e.preventDefault(); box.classList.add('over'); };
  box.ondragleave = () => box.classList.remove('over');
  box.ondrop = (e) => { e.preventDefault(); take(e.dataTransfer.files[0]); };
  return box;
}

async function put(entries, onBytes) {
  onBytes(0, entries.reduce((n, e) => n + e.data.size, 0));
  for (const e of entries) await write(S.root, e.path, e.data, (n) => onBytes(n));
}
const blobs = (files) => files.map((f) => ({ path: f.path, data: new Blob([f.data]) }));

// ---- 步骤 ----
const steps = [
  {
    title: () => T('认型号', 'Check the model'),
    done: () => S.model?.ok && S.agreed,
    sum: () => S.model?.name,
    body() {
      if (S.model && !S.model.ok) return wrongModel();
      if (S.model) return [
        p(T(`认出来了：${S.model.name}。`, `Found: ${S.model.name}.`)),
        p(T('动手以前看一遍：', 'Read this before you start:')),
        ...agreements(),
      ];
      const typed = el('input', { type: 'text', maxLength: 19, autocomplete: 'off', spellcheck: false, placeholder: 'B024', id: 'serial' });
      typed.setAttribute('aria-label', T('序列号前四位', 'First four characters of the serial number'));
      const check = () => { const m = modelOf(typed.value); if (m) setModel(m); else { S.error = T('要序列号的前四位。', 'Enter the first four characters of the serial number.'); render(); } };
      return [
        p(T('打开 Kindle 的飞行模式，用 USB 线接到电脑。网页从 USB 上读序列号，看是哪一代。序列号不存，也不发出去。',
          'Turn on airplane mode on the Kindle and connect it with a USB cable. The page reads the serial number over USB to find the model. It does not store or send the number.')),
        row(btn(T('认一下我的 Kindle', 'Check my Kindle'), readUsb, true, !navigator.usb)),
        el('details', { open: !navigator.usb || S.manual }, el('summary', { textContent: T('读不到？自己填序列号的前四位', 'Not found? Enter the first four characters of the serial number') }),
          p(T('在 Kindle 上：设置 → 菜单 → 设备信息。Paperwhite 第一代 Wi‑Fi 版是 B024。', 'On the Kindle: Settings → Menu → Device Info. A Paperwhite 1 (Wi‑Fi) starts with B024.')),
          row(typed, btn(T('看型号', 'Check'), check, false))),
      ];
    },
  },
  {
    title: () => T('选 Kindle 的盘', 'Choose the Kindle drive'),
    done: () => !!S.drive,
    sum: () => T('能读能写', 'Ready to read and write'),
    body: () => [
      p(T('Kindle 接上以后，电脑上多出一个叫 Kindle 的盘。在弹出来的窗口里选这个盘，再点「允许」。', 'The connected Kindle appears as a drive named Kindle. Select that drive in the window, then select Allow.')),
      p(T('没有这个盘：Kindle 可能在 USBNetwork 模式。在 Kindle 的搜索栏输入 ;un，再插线。', 'No drive? The Kindle may be in USBNetwork mode. Type ;un in the Kindle search bar, then reconnect.')),
      row(btn(T('选盘', 'Choose the drive'), pickDrive)),
    ],
  },
  {
    title: () => T('把固件换成 5.3.3', 'Install firmware 5.3.3'),
    done: () => S.fw === '5.3.3',
    sum: () => '5.3.3',
    body() {
      if (S.written.firmware) return [
        note(p(T('先不要推出，也不要拔线。先推出或拔线，5.6 的系统会删掉这个包。', 'Do not eject and do not unplug yet. If you do, firmware 5.6 deletes the package.'))),
        list(T('线插着，等 2 分钟。', 'Keep the cable connected and wait 2 minutes.'),
          T('按住电源键约 20 秒，直到 Kindle 重启。', 'Hold the power button for about 20 seconds, until the Kindle restarts.'),
          T('它自己装 5.3.3，再重启一次。', 'It installs 5.3.3 and restarts again.'),
          T('看一眼设置 → 菜单 → 设备信息，确认是 5.3.3。飞行模式要还开着。', 'Check Settings → Menu → Device Info. It must show 5.3.3. Airplane mode must still be on.')),
        row(btn(T('是 5.3.3，已经插回来', 'It shows 5.3.3, and it is plugged in'), async () => { S.written.firmware = false; S.fw = '5.3.3'; await pickDrive(); }),
          btn(T('不是 5.3.3，再来一次', 'It does not, try again'), () => { S.written.firmware = false; render(); }, false)),
      ];
      return [
        p(T('在 Kindle 上看：设置 → 菜单 → 设备信息。固件版本是 5.3.3 吗？VibePaper 只在 5.3.3 上验过。', 'On the Kindle, open Settings → Menu → Device Info. Is the firmware version 5.3.3? VibePaper was tested on 5.3.3 only.')),
        row(btn(T('已经是 5.3.3', 'It is 5.3.3'), () => { S.fw = '5.3.3'; render(); }, false)),
        p(T('不是的话，装 Amazon 自己的 5.3.3。这一步由 Kindle 改写它自己的系统。', 'If not, install Amazon’s own 5.3.3. In this step the Kindle rewrites its own system.')),
        need('firmware'),
        row(btn(T('把 5.3.3 写到 Kindle', 'Copy 5.3.3 to the Kindle'), () => work(T('在写升级包', 'Copying the package'), async (on) => {
          await look(S.root); await noBins(THIRD.firmware.name);
          await put([{ path: THIRD.firmware.name, data: S.files.firmware }], on); unplugged('firmware');
        }), true, !S.files.firmware)),
      ];
    },
  },
  {
    title: () => T('越狱', 'Jailbreak'),
    done: () => S.drive.jailbreak,
    sum: () => T('盘上有越狱的文件', 'Found on the drive'),
    body: () => S.written.jailbreak ? [
      list(eject(), T('在 Kindle 上：设置 → 菜单 → 更新您的 Kindle。', 'On the Kindle: Settings → Menu → Update Your Kindle.'), [T('屏底下出现 ', 'The bottom of the screen shows '), code('**** JAILBREAK ****'), T('。', '.')], T('插回来。', 'Plug it back in.')),
      replug('jailbreak'),
    ] : [
      p(T('让 Kindle 肯跑不是 Amazon 出的程序。', 'This lets the Kindle run programs that are not from Amazon.')),
      need('jailbreak'),
      row(btn(T('把越狱的文件写到 Kindle', 'Copy the jailbreak files'), () => work(T('在解包、写盘', 'Unpacking and copying'), async (on) => {
        await look(S.root); await noBins();
        const zip = untar(await unxz(S.files.jailbreak)).find((f) => /(^|\/)kindle-5\.4-jailbreak\.zip$/.test(f.path));
        if (!zip) throw new Said('包里没有 kindle-5.4-jailbreak.zip。', 'kindle-5.4-jailbreak.zip is not in the archive.');
        await put(blobs(await unzip(zip.data)), on); unplugged('jailbreak');
      }), true, !S.files.jailbreak)),
    ],
  },
  {
    title: () => T('装 hotfix', 'Install the hotfix'),
    done: () => S.drive.hotfix,
    sum: () => T('盘上有 libkh', 'libkh found on the drive'),
    body: () => S.written.hotfix ? [
      list(eject(), T('在 Kindle 上：设置 → 菜单 → 更新您的 Kindle。', 'On the Kindle: Settings → Menu → Update Your Kindle.'), T('等它装完，插回来。', 'Wait for the installation, then plug it back in.')),
      replug('hotfix'),
    ] : [
      p(T('让越狱留得住。', 'This makes the jailbreak permanent.')), need('hotfix'),
      row(btn(T('把 hotfix 写到 Kindle', 'Copy the hotfix'), () => work(T('在写盘', 'Copying'), async (on) => {
        await look(S.root); await noBins(THIRD.hotfix.name);
        await put([{ path: THIRD.hotfix.name, data: S.files.hotfix }], on); unplugged('hotfix');
      }), true, !S.files.hotfix)),
    ],
  },
  {
    title: () => T('装 USBNetwork', 'Install USBNetwork'),
    done: () => S.drive.usbnet,
    sum: () => T('盘上有 usbnet', 'usbnet found on the drive'),
    body: () => S.written.usbnet ? [
      list(eject(), [T('在 Kindle 的搜索栏输入 ', 'In the Kindle search bar, type '), code(';log mrpi'), T('，按回车。', ' and press Enter.')], T('等它装完、自己重启，插回来。', 'Wait until it finishes and restarts, then plug it back in.')),
      replug('usbnet'),
    ] : [
      p(T('VibePaper 靠它在 Kindle 开机时起来。另一个包（MRPI）是装它用的。', 'VibePaper uses it to start when the Kindle boots. The other package (MRPI) installs it.')),
      need('mrpi'), need('usbnet'),
      row(btn(T('把两个包写到 Kindle', 'Copy both packages'), () => work(T('在解包、写盘', 'Unpacking and copying'), async (on) => {
        await look(S.root); await noBins();
        const tool = untar(await unxz(S.files.mrpi)).filter((f) => /^(extensions|mrpackages)\//.test(f.path));
        const net = untar(await unxz(S.files.usbnet)).find((f) => /(^|\/)Update_usbnet_[^/]*_install_touch_pw\.bin$/.test(f.path));
        if (!tool.length || !net) throw new Said('包里的文件和说的不一样。', 'The archives do not hold the expected files.');
        await put(blobs([...tool, { path: 'mrpackages/' + net.path.split('/').pop(), data: net.data }]), on); unplugged('usbnet');
      }), true, !(S.files.mrpi && S.files.usbnet))),
    ],
  },
  {
    title: () => T('装 VibePaper', 'Install VibePaper'),
    done: () => S.drive.files && S.drive.hook && !S.drive.stay,
    sum: () => T('文件都在盘上', 'All files are on the drive'),
    body: () => [
      p(T('把系统写进用户盘的 vp 文件夹。你的书不动，出厂系统的分区也不动。', 'This writes the system to the vp folder on the user drive. Your books and the stock system partitions stay as they are.')),
      S.manifest === null
        ? note(p(T('安装文件还没有发布，这一步现在做不了。前面几步已经做的不用重来。', 'The install files are not published yet, so this step is not available. You do not need to repeat the earlier steps.')))
        : S.manifest && p(T(`这一版是 ${S.manifest.version}，要空出 150 MB。`, `This is version ${S.manifest.version}. It needs 150 MB of free space.`)),
      row(btn(T('写到 Kindle', 'Copy to the Kindle'), install, true, !S.manifest)),
    ],
  },
  {
    title: () => T('第一次开机', 'Start VibePaper'),
    done: () => S.done,
    sum: () => T('装好了', 'Installed'),
    body: () => [
      S.drive.log && trouble(),
      list(eject(),
        T('重启 Kindle：设置 → 菜单 → 重新启动。线不要插着。', 'Restart the Kindle: Settings → Menu → Restart. Keep the cable unplugged.'),
        T('先看到原来的 Kindle 开机，一分半钟左右屏上是 VibePaper。', 'The normal Kindle startup appears first. VibePaper appears after about 90 seconds.')),
      row(btn(T('看到 VibePaper 了', 'I see VibePaper'), () => { S.done = true; render(); }),
        btn(T('没进去，插回来看记录', 'It did not start: plug in and read the log'), pickDrive, false),
        btn(T('重新写一遍', 'Copy the files again'), install, false, !S.manifest)),
    ],
  },
];

function agreements() {
  const items = [
    T('飞行模式开着，装完以前不连 Wi‑Fi。连上网它会自己升级。', 'Airplane mode is on. Wi‑Fi stays off until the installation ends, because the Kindle updates itself when it is online.'),
    T('电够，里面要紧的书和笔记已经拷到电脑上。', 'The battery is charged, and important books and notes are copied to the computer.'),
    T('我知道换固件和越狱有风险，设备可能坏，后果自己担。', 'I know that firmware changes and jailbreaks carry risk. The device can break, and that is my responsibility.'),
  ];
  const go = btn(T('下一步', 'Next'), () => { S.agreed = true; render(); }, true, true);
  const boxes = items.map((t) => { const c = el('input', { type: 'checkbox', onchange: () => { go.disabled = !boxes.every((b) => b.checked); } }); c.label = t; return c; });
  return [...boxes.map((c) => el('label', { className: 'check' }, c, el('span', { textContent: c.label }))), row(go)];
}

function wrongModel() {
  const m = S.model;
  return [
    el('div', { className: 'err' }, p(el('b', { textContent: m.near ? T(`这是 ${m.name}。还没在它上面试过，不能装。`, `This is a ${m.name}. VibePaper was never tested on it, so you cannot install it.`)
      : T(`这不是 Paperwhite 第一代（${m.name || '型号代码 ' + m.code}）。不能装。`, `This is not a Paperwhite 1 (${m.name || 'model code ' + m.code}). You cannot install VibePaper on it.`) })),
    p(T('VibePaper 的内核是照 Paperwhite 第一代 Wi‑Fi 版写的，别的型号屏和芯片不一样。网页没有往你的 Kindle 里写任何东西。', 'The VibePaper kernel is written for the Paperwhite 1 Wi‑Fi. Other models have a different screen and chips. This page wrote nothing to your Kindle.'))),
    p(link(REPO + '/issues', T('想在这个型号上用，去 GitHub 上说一声', 'Ask for this model on GitHub'))),
    row(btn(T('换一台', 'Check another Kindle'), () => { S.model = null; sessionStorage.removeItem('model'); render(); }, false)),
  ];
}
function setModel(m) { S.model = m; S.error = null; sessionStorage.setItem('model', JSON.stringify(m)); render(); }

async function readUsb() {
  let d;
  try { d = await navigator.usb.requestDevice({ filters: [{ vendorId: 0x1949 }] }); }
  catch (e) { S.manual = true; S.error = e.name === 'NotFoundError' ? T('没有选到 Kindle。列表是空的话，换一根能传数据的线，或者在下面自己填。', 'No Kindle was selected. If the list is empty, use a cable that carries data, or enter the number below.') : explain(e); render(); return; }
  const m = modelOf(d.serialNumber);
  if (m) setModel(m);
  else { S.manual = true; S.error = T('这个设备没有报序列号。在下面自己填前四位。', 'The device did not report a serial number. Enter the first four characters below.'); render(); }
}

const REASON = {
  'FW-MODEL': () => T('Kindle 自己核对了型号：不是 Paperwhite 第一代，所以没有起。', 'The Kindle checked its own model. It is not a Paperwhite 1, so VibePaper did not start.'),
  'FW-KERNEL': () => T('出厂系统不是 5.3.3 的那一版。', 'The stock system is not version 5.3.3.'),
  'FW-WAVEFORM': () => T('没有找到这台设备的屏幕波形文件，或者不止一个。', 'The display waveform file of this device is missing, or there is more than one.'),
  'FW-WIFI': () => T('没有找到这台设备的 Wi‑Fi 固件。', 'The Wi‑Fi firmware of this device is missing.'),
  'FW-SIZE': () => T('波形文件比预想的大。', 'The waveform file is larger than expected.'),
  'FW-WRITE': () => T('Kindle 写不了用户盘。看看是不是满了。', 'The Kindle cannot write to the user drive. Check the free space.'),
};
function trouble() {
  const why = REASON[S.drive.code]?.();
  return note(p(why ? T('上次没有起来。', 'The last start failed. ') + why : T('上次开机的记录：', 'Log of the last start:')),
    el('details', {}, el('summary', { textContent: T('记录', 'Log') }), el('pre', { textContent: S.drive.log })),
    p(link(REPO + '/issues', T('带着这段记录去 GitHub 上问', 'Ask on GitHub, with this log'))));
}

async function install() {
  await work(T('在下载、核对、写盘', 'Downloading, checking and copying'), async (on) => {
    await look(S.root);
    if (!S.drive.usbnet) throw new Said('盘上没有 usbnet。', 'usbnet is not on the drive.');
    const m = S.manifest;
    on(0, m.files.reduce((n, f) => n + f.size + f.download, 0));
    // STAY 在的时候 Kindle 开机不跳。先放它，全写完再拿掉：写到一半断了，设备还是普通的 Kindle。
    await write(S.root, 'vp/STAY', new Blob(['installing\n']));
    for (const f of m.files) {
      if (f.keep && await S.root.getDirectoryHandle('vp').then((d) => d.getFileHandle(f.to.slice(3))).then((h) => h.getFile()).then((x) => x.size === f.size).catch(() => false)) { on(f.size + f.download); continue; }
      await write(S.root, f.to, await download('images/', f, on), on);
    }
    await remove(S.root, 'vp/STAY');
    S.drive = await readDrive(S.root);
  });
}

async function uninstall() {
  if (!S.root) { await pickDrive(); if (!S.root) return; }
  await work(T('在拿掉', 'Removing'), async () => {
    await remove(S.root, 'usbnet/bin/emergency.sh');
    S.drive = await readDrive(S.root); S.removed = true;
  });
}

// ---- 画 ----
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  document.title = T('把 VibePaper 装到 Kindle 上', 'Install VibePaper on a Kindle');
  document.getElementById('lang').textContent = zh ? 'English' : '中文';
  const can = 'showDirectoryPicker' in window;
  document.getElementById('intro').replaceChildren(
    el('h1', { textContent: T('把 VibePaper 装到 Kindle 上', 'Install VibePaper on a Kindle') }),
    el('p', { className: 'lead', textContent: T('让 2012 年的 Kindle Paperwhite 接着用：微信读书、自己的书。不用命令行，跟着这一页做。', 'Keep a 2012 Kindle Paperwhite in use, with WeRead and your own books. No command line: follow this page.') }),
    el('p', { className: 'muted', textContent: T('只支持 Kindle Paperwhite 第一代 Wi‑Fi 版。第一步先认型号，不对就不往下走。', 'Only the Kindle Paperwhite 1 (Wi‑Fi) is supported. The first step checks the model and stops if it is a different one.') }),
    can ? '' : el('div', { className: 'err' }, T('这个浏览器写不了 Kindle 的盘。用电脑上的 Chrome 或 Edge 打开这一页。', 'This browser cannot write to the Kindle drive. Open this page in Chrome or Edge on a computer.')));
  let now = steps.findIndex((s, i) => !(i >= 3 && !S.drive) && !s.done());
  if (now < 0) now = steps.length;
  document.getElementById('steps').replaceChildren(...(can ? steps : []).map((s, i) => {
    const li = el('li', { className: i < now ? 'past' : i === now ? 'now' : 'later' });
    if (i === now) li.setAttribute('aria-current', 'step');
    const main = el('div', {}, el('h2', { textContent: s.title() }));
    if (i < now) main.append(el('p', { className: 'sum', textContent: s.sum() || '' }));
    if (i === now) {
      const body = el('div', { className: 'body' });
      if (S.busy) body.append(p(S.busy.label + '…'), el('progress', S.busy.total ? { max: S.busy.total, value: S.busy.done } : {}), el('p', { className: 'muted', textContent: T('不要拔线，不要关这一页。', 'Do not unplug the cable or close this page.') }));
      else body.append(...s.body().filter(Boolean));
      if (S.error) { const e = el('div', { className: 'err', textContent: S.error }); e.setAttribute('role', 'alert'); body.prepend(e); }
      main.append(body);
    }
    li.append(el('span', { className: 'num', textContent: i < now ? '✓' : i + 1 }), main);
    return li;
  }));
  document.getElementById('after').replaceChildren(...(can ? [
    el('h2', { textContent: T('回到原来的 Kindle', 'Go back to the normal Kindle') }),
    p(T('装好以后，插着充电的 USB 线重启，Kindle 会留在原来的系统，电脑上也能看到它的盘。拔了线重启，又进 VibePaper。', 'After installation, restart with a powered USB cable connected. The Kindle stays in its normal system and appears as a drive. Restart without the cable to enter VibePaper again.')),
    p(T('不想再自己进 VibePaper，点下面这个。你的书和 VibePaper 的数据都留着。', 'To stop VibePaper from starting, use this button. Your books and the VibePaper data stay on the device.')),
    S.removed ? p(T('拿掉了。推出、拔线、重启，就是原来的 Kindle。', 'Removed. Eject, unplug and restart to use the normal Kindle.')) : row(btn(T('不再自己进 VibePaper', 'Stop starting VibePaper'), uninstall, false, !!S.busy)),
    el('p', { className: 'muted' }, T('手动的做法和源码：', 'Manual steps and source code: '), link(REPO, 'github.com/longzhi/vibepaper')),
  ] : []));
}
document.getElementById('lang').onclick = () => { zh = !zh; localStorage.setItem('lang', zh ? 'zh' : 'en'); render(); };
window.addEventListener('beforeunload', (e) => { if (S.busy) e.preventDefault(); });
render();
S.manifest = await fetch('images/manifest.json').then((r) => (r.ok ? r.json() : null)).catch(() => null);
if (!S.busy) render();
