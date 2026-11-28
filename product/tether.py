#!/usr/bin/env python3
"""让 Kindle 经 USB 调试线借这台电脑的网。板子的 Wi‑Fi 没通时用。只给调试用。

  python3 product/tether.py            # 听在 8888，只收调试线那个网段（192.168.7.x）来的连接
  python3 product/tether.py 127.0.0.1 8889 127.   # 换地址、端口、允许的来源前缀（在 QEMU 里试用）

设备那头：内核命令行加 qing.dev=1 qing.proxy=http://192.168.7.100:8888（qingos 的 qnet::dev_proxy）。
这是一个只会 CONNECT 的 HTTP 代理，外加两件事：设备问 http://qing.time/ 时，回这台电脑现在的时间；
设备问 http://qing.update/… 时，给 out/releases 里的文件（开发时的升级服务器，docs/ota.md）。
设备的时钟从 1970 年走起，不先对时，HTTPS 的证书验不过。
只记连了哪个主机，不记内容。
"""
import asyncio, os, sys, time

# 听在所有地址上：调试线的网卡在设备重启时会消失再出现，只绑它的地址就要跟着重绑。
# 所以改成看来源：不是调试线网段来的连接直接关，家里的局域网用不了这个代理。
HOST = sys.argv[1] if len(sys.argv) > 1 else "0.0.0.0"
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 8888
ALLOW = sys.argv[3] if len(sys.argv) > 3 else "192.168.7."
# 开发时的发布放在这里（product/release.sh 写）。设备问 http://qing.update/… 时从这里给。
RELEASES = os.environ.get("VP_RELEASES") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "releases")


async def pipe(r, w):
    try:
        while data := await r.read(65536):
            w.write(data)
            await w.drain()
    except Exception:
        pass
    finally:
        try:
            w.close()
        except Exception:
            pass


async def handle(r, w):
    peer = (w.get_extra_info("peername") or ("",))[0]
    if not peer.startswith(ALLOW):
        w.close()
        return
    try:
        head = await asyncio.wait_for(r.readuntil(b"\r\n\r\n"), 10)
        line = head.split(b"\r\n", 1)[0].decode("latin1")
        method, target, _ = line.split(" ", 2)
        if method == "CONNECT":
            host, _, port = target.rpartition(":")
            print(time.strftime("%H:%M:%S"), "CONNECT", host, flush=True)
            ur, uw = await asyncio.wait_for(asyncio.open_connection(host, int(port)), 10)
            w.write(b"HTTP/1.1 200 Connection established\r\n\r\n")
            await w.drain()
            await asyncio.gather(pipe(r, uw), pipe(ur, w))
        elif target.startswith("http://qing.time"):
            print(time.strftime("%H:%M:%S"), "time", flush=True)
            w.write(f"HTTP/1.1 200 OK\r\nX-Unix-Time: {time.time():.3f}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".encode())
            await w.drain()
            w.close()
        elif method == "GET" and target.startswith("http://qing.update/"):
            # 开发时的升级服务器：设备的 [update] url 写 http://qing.update，文件从 out/releases 里给。
            rel = os.path.normpath(target[len("http://qing.update/"):].split("?", 1)[0])
            path = os.path.join(RELEASES, rel)
            if rel.startswith("..") or os.path.isabs(rel) or not os.path.isfile(path):
                print(time.strftime("%H:%M:%S"), "update 404", rel, flush=True)
                w.write(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            else:
                data = open(path, "rb").read()
                print(time.strftime("%H:%M:%S"), "update", rel, len(data), flush=True)
                w.write(f"HTTP/1.1 200 OK\r\nContent-Length: {len(data)}\r\nConnection: close\r\n\r\n".encode() + data)
            await w.drain()
            w.close()
        else:
            w.write(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            await w.drain()
            w.close()
    except Exception as e:
        print(time.strftime("%H:%M:%S"), "error", type(e).__name__, flush=True)
        try:
            w.write(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            await w.drain()
            w.close()
        except Exception:
            pass


async def main():
    server = await asyncio.start_server(handle, HOST, PORT)
    print("代理在", HOST, PORT, "只收", ALLOW + "x", flush=True)
    async with server:
        await server.serve_forever()


asyncio.run(main())
