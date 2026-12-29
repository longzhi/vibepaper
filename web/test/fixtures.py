#!/usr/bin/env python3
"""造测试用的假文件：假的安装文件（过 web/build.sh）和假的越狱包。真的包不进仓库，也不下载。
   web/test/fixtures.py <新目录>"""
import gzip, io, lzma, pathlib, sys, tarfile, zipfile, os

o = pathlib.Path(sys.argv[1]); inp = o / "in"; dl = o / "dl"
inp.mkdir(parents=True); dl.mkdir()

def newc(files):
    b = b""
    for i, (n, d) in enumerate([*files, ("TRAILER!!!", b"")]):
        h = b"070701" + b"".join(b"%08X" % v for v in (i, 33188, 0, 0, 1, 0, len(d), 0, 0, 0, 0, len(n) + 1, 0)) + n.encode() + b"\0"
        b += h + b"\0" * (-len(h) % 4) + d + b"\0" * (-len(d) % 4)
    return b

conf = b'[console]\ncode = ""\ndefault_on = false\n[update]\nversion = "9.9.9"\nbuild = "test"\n'
(inp / "rootfs.cpio.gz").write_bytes(gzip.compress(newc([("./etc/qing.toml", conf), ("./blob", os.urandom(22 << 20))])))
(inp / "boot-generic.img").write_bytes(os.urandom(3 << 20) + b"\xd0\x0d\xfe\xed" + b"bootargs qing.slot=a linux,initrd-start")
(inp / "kload").write_bytes(b"kload"); (inp / "kexec-mod.ko").write_bytes(b"ko")
(inp / "state-empty.img").write_bytes(bytes(1080) + b"\x53\xef" + bytes((8 << 20) - 1082))

def txz(name, files):
    with tarfile.open(dl / name, "w:xz") as t:
        for n, d in files:
            i = tarfile.TarInfo(n); i.size = len(d); t.addfile(i, io.BytesIO(d))
z = io.BytesIO()
with zipfile.ZipFile(z, "w", zipfile.ZIP_DEFLATED) as f:
    for n in ("a.sh", "jb.sh", "bridge.sh", "Update_jb_$(cd mnt && cd us && sh jb.sh).bin"): f.writestr(n, n * 500)
    f.writestr(zipfile.ZipInfo("stored"), b"x")
txz("kindle-jailbreak-1.16.N-r19426.tar.xz", [("README", b"r"), ("kindle-5.4-jailbreak.zip", z.getvalue())])
long = "extensions/MRInstaller/" + "d" * 90 + "/libotautils"
txz("kual-mrinstaller-1.7.N-r19303.tar.xz", [("extensions/MRInstaller/bin/mrinstaller.sh", b"mr"), (long, b"long"), ("mrpackages/.keep", b""), ("ChangeLog", b"no")])
txz("kindle-usbnet-0.22.N-r19297.tar.xz", [("Update_usbnet_0.22.N_install_touch_pw.bin", os.urandom(300000)), ("Update_usbnet_0.22.N_install_k3.bin", b"no")])
(dl / "Update_hotfix_universal.bin").write_bytes(os.urandom(100000))
(dl / "update_kindle_5.3.3.bin").write_bytes(os.urandom(5 << 20))
