#!/usr/bin/env python3
"""把机型的配置改成给别人用的一份，打印新目录。开发时的几样（固定的口令、名字、地点）不带出去。
   product/public-machine.py <机型的目录> <新目录>"""
import pathlib, re, shutil, sys, tomllib

src, dst = map(pathlib.Path, sys.argv[1:])
text = (src / "qing.toml").read_text()
for old, new in [
    (r'(?m)^code = "\d+".*$', 'code = ""\ndefault_on = false'),
    (r'(?m)^place = \{.*$\n', ""),
    (r'(?m)^name = "dragon"$', 'name = "you"'),
]:
    text, n = re.subn(old, lambda _: new, text)
    if n != 1:
        sys.exit(f"{src}/qing.toml 里该有一处 {old}，找到 {n} 处")
c = tomllib.loads(text)
assert c["console"]["code"] == "" and c["console"]["default_on"] is False and "place" not in c["device"]
shutil.copytree(src, dst, dirs_exist_ok=True)
(dst / "qing.toml").write_text(text)
print(dst.resolve())
