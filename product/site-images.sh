#!/usr/bin/env bash
# 打包网页安装用的文件：读 out/kindlepw1，写 out/site（不进仓库）。做法在 docs/site.md。
# 这些文件给所有人用，所以先查：boot.img 是通用的，根文件系统不是开发用的，QingOS 是 product/qingos.toml 固定的那个标签。不对就停。
#   product/site-images.sh [放安装文件的目录] [产物的目录]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
IN=$(cd "${1:-$HERE/../out/kindlepw1}" && pwd)
# 远端的标签要指着 qingos.toml 写的提交（和 release.sh 查的一样）。带说明的标签：^{} 那一行才是它指着的提交。
read -r QV QREV < <(python3 -c 'import tomllib,sys; c=tomllib.load(open(sys.argv[1],"rb")); print(c["version"], c["rev"])' "$HERE/qingos.toml") \
  || { echo "product/qingos.toml 要写 version 和 rev" >&2; exit 1; }
TAG=$(git ls-remote --tags https://github.com/second-state/qingos "refs/tags/v$QV^{}") || { echo "连不上 qingos 的远端，查不了标签" >&2; exit 1; }
TAG=${TAG%%[[:space:]]*}
[ "$TAG" = "$QREV" ] || { echo "不出：远端的标签 v$QV 指着 ${TAG:-（没有这个标签）}，product/qingos.toml 写的是 $QREV" >&2; exit 1; }
exec python3 -I - "$IN" "$HERE/.." "${2:-$HERE/../out/site}" <<'PY'
import gzip, hashlib, json, pathlib, re, shutil, sys, tomllib

src, repo, out = map(pathlib.Path, sys.argv[1:])
kexec = repo / "kernel/kexec"
PART = 20 * 1024 * 1024  # Cloudflare 一个静态文件最大 25 MiB


def stop(why):
    sys.exit("不出：" + why)


def read(path):
    if not path.is_file():
        stop(f"没有 {path}")
    return path.read_bytes()


def cpio(data):
    """newc 的 cpio：{名字: 内容}"""
    at, files = 0, {}
    while True:
        if data[at:at + 6] != b"070701":
            stop("rootfs.cpio.gz 不是 newc 的 cpio")
        f = [int(data[at + 6 + i * 8:at + 14 + i * 8], 16) for i in range(13)]
        name = data[at + 110:at + 110 + f[11] - 1].decode()
        at = (at + 110 + f[11] + 3) & ~3
        if name == "TRAILER!!!":
            return files
        files[name.removeprefix("./")] = data[at:at + f[6]]
        at = (at + f[6] + 3) & ~3


boot = read(src / "boot-generic.img")
dtb = boot[boot.rfind(b"\xd0\x0d\xfe\xed"):]
if b"linux,initrd-start" not in dtb:
    stop("boot-generic.img 不是通用的：要用 GENERIC=1 kernel/build.sh 出")
for word in (b"qing.dev=1", b"qing.exec", b"qing.proxy", b"qing.usbhost"):
    if word in dtb:
        stop(f"boot-generic.img 的内核命令行里有 {word.decode()}")

rootfs = read(src / "rootfs.cpio.gz")
files = cpio(gzip.decompress(rootfs))
if any(n == "debug" or n.startswith("debug/") for n in files):
    stop("根文件系统是调试用的那份")
if files.get("etc/qing/model.key"):
    stop("根文件系统里有模型 key")
if "etc/qing.toml" not in files:
    stop("根文件系统里没有 etc/qing.toml")
conf = tomllib.loads(files["etc/qing.toml"].decode())
con = conf.get("console", {})
if con.get("code") or con.get("default_on", True):
    stop("控制台的口令是固定的，或者开机就开着：用 VP_PUBLIC=1 product/pack-kindle.sh 出")
build = conf["update"].get("build", "")
if "-dirty" in build:
    stop("根文件系统是从没提交的代码出的")
pin = tomllib.loads((repo / "product/qingos.toml").read_text())
got = re.match(r"qingos ([0-9a-f]{7,40}) ", build)
if not got or not pin["rev"].startswith(got[1]):
    stop(f"根文件系统的构建记录是「{build}」，要 QingOS v{pin['version']}（{pin['rev'][:12]}）")

state = read(src / "state-empty.img")
if state[1080:1082] != b"\x53\xef":
    stop("state-empty.img 不是 ext4")
env = b'BOOT_ORDER="a b"\nBOOT_a_LEFT="3"\nBOOT_b_LEFT="3"\n'
# 顺序就是写盘的顺序。钩子放最后：前面的都齐了，Kindle 开机才会跳。
items = [
    ("vp/kexec-mod.ko", read(src / "kexec-mod.ko"), {}),
    ("vp/kload", read(src / "kload"), {}),
    ("vp/getfw.sh", read(kexec / "getfw.sh"), {}),
    ("vp/a/boot.img", boot, {}),
    ("vp/a/rootfs.cpio.gz", rootfs, {}),
    ("vp/state.img", state, {"gzip": True, "keep": True}),  # 已经有就不盖：登录和设置在里面
    ("vp/boot.sh", read(kexec / "boot.sh"), {}),
    ("vp/boot.env", env, {}),
    ("vp/USB_STAYS", b"see kernel/kexec/auto.sh\n", {}),
    ("usbnet/bin/emergency.sh", read(kexec / "auto.sh"), {}),
]
if out.exists():
    if any(out.iterdir()) and not (out / "manifest.json").exists():
        stop(f"{out} 里有别的东西")
    shutil.rmtree(out)
out.mkdir(parents=True)
version = conf["update"]["version"]
# 网页的仓库照 from 去取这些文件。
manifest = {"version": version, "from": f"https://github.com/longzhi/vibepaper/releases/download/v{version}/", "qingos": "v" + pin["version"], "build": build, "files": []}
for to, data, extra in items:
    sha = hashlib.sha256(data).hexdigest()
    sent = gzip.compress(data, 9, mtime=0) if extra.get("gzip") else data
    parts = []
    for i in range(0, len(sent), PART):
        # 名字带内容的散列：换了版本，浏览器不会拿到旧的。
        chunk = sent[i:i + PART]
        name = re.sub(r"[^a-z0-9]+", "-", to.lower()) + "." + hashlib.sha256(chunk).hexdigest()[:12]
        (out / name).write_bytes(chunk)
        parts.append(name)
    manifest["files"].append({"to": to, "size": len(data), "download": len(sent), "sha256": sha, "parts": parts, **extra})
(out / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=1))
print(f"   {manifest['version']}：{len(items)} 个文件，{sum(f['download'] for f in manifest['files']) / 1e6:.1f} MB，在 {out}")
PY
