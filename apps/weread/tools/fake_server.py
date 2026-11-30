#!/usr/bin/env python3
"""假的微信读书服务端，给虚拟机里的 app 用。数据是 `dump_fixtures_for_fake_server` 出的。

  WEREAD_FIXTURES=/tmp/fx cargo test -p weread dump_fixtures_for_fake_server
  python3 apps/weread/tools/fake_server.py /tmp/fx 8765

app 这头：设置项 WEREAD_BASE 写 http://10.0.2.2:8765（QEMU 里宿主机的地址）。
登录：第三次问就算扫了、在手机上点了确认。之后的请求要带登录得到的 cookie。
封面：书架和搜索的数据里没有封面的地址，所以 app 不取封面。
搜索：不用登录。搜什么字都回同样的 4 本，说后面还有；带 maxIdx 的那一次回另外 2 本。
"""
import json, os, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

FX, PORT = sys.argv[1], int(sys.argv[2])
read = lambda name: open(os.path.join(FX, name), "rb").read()
IDS = json.loads(read("chapter-ids.json"))
polls = {"n": 0}


class H(BaseHTTPRequestHandler):
    def reply(self, body, kind="application/json"):
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def authed(self):
        c = self.headers.get("Cookie", "")
        return "wr_vid=7788" in c and "wr_skey=SKEY1" in c

    def do_GET(self):
        p = self.path
        print("GET", p.split("?")[0], flush=True)
        if p.startswith("/api/auth/getLoginUid"):
            polls["n"] = 0
            return self.reply({"uid": "0f8fad5b-d9cb-469f-a165-70867728950e"})
        if p.startswith("/api/auth/getLoginInfo"):
            polls["n"] += 1
            if polls["n"] < 3:
                return self.reply({"succeed": False, "logicCode": "WAIT"})
            return self.reply({"succeed": True, "webLoginVid": 7788, "accessToken": "SKEY1", "refreshToken": "RT"})
        if p.startswith("/web/search/global"):
            return self.reply(read("search-more.json" if "maxIdx=" in p else "search.json"))
        if p.startswith("/web/") and not self.authed():
            return self.reply({"errCode": -2012, "errMsg": "登录超时"})
        if p.startswith("/web/shelf/sync"):
            return self.reply(read("shelf.json"))
        if p.startswith("/web/book/getProgress"):
            return self.reply(read("progress.json"))
        if p.startswith("/web/reader/"):
            return self.reply(read("reader.html"), "text/html")
        self.reply({})

    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(n) or b"{}")
        p = self.path
        print("POST", p, flush=True)
        if p.startswith("/web/") and not self.authed():
            return self.reply({"errCode": -2012, "errMsg": "登录超时"})
        if p.startswith("/web/book/chapterInfos"):
            return self.reply(read("chapters.json"))
        if p.startswith("/web/book/chapter/"):
            uid = IDS.get(body.get("c", ""))
            name = p.rsplit("/", 1)[1]
            if uid is None or body.get("ps") != "abc123ps" or not body.get("s"):
                return self.reply({})
            return self.reply(read(f"shard-{uid}-{name}.txt"), "text/plain")
        if p.startswith("/web/book/read"):
            return self.reply({"succ": 1})
        self.reply({})

    def log_message(self, *a):
        pass


ThreadingHTTPServer(("0.0.0.0", PORT), H).serve_forever()
