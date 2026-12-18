#!/usr/bin/env python3
"""Canlı giriş testi (ekrana dokunur!): MCP aracılığıyla x,y'ye tıklar ve yazı yazar.
Kullanım: python3 scripts/live_body.py X Y "metin" """
import json, subprocess, sys
x, y, text = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
p = subprocess.Popen(["target/debug/vyra-mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
for name, args in [("click", {"x": x, "y": y}), ("type_text", {"text": text})]:
    r = call("tools/call", {"name": name, "arguments": args})["result"]
    print(name, "->", r["content"][0]["text"], "HATA" if r.get("isError") else "")
p.stdin.close(); p.wait(timeout=5); print(p.stderr.read()[:300])
