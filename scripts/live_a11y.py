#!/usr/bin/env python3
"""Canlı erişilebilirlik testi (ekrana dokunur!): kcalc'ta snapshot → id ile tıklama: 7 + 5 = → 12 görünmeli."""
import json, subprocess, re, sys, time
p = subprocess.Popen(["target/debug/vyra-mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
def tool(n, **a):
    r = call("tools/call", {"name": n, "arguments": a})["result"]
    return r["content"][0]["text"], r.get("isError", False)
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
snap, _ = tool("snapshot", app="kcalc", max_nodes=300)
print(snap[:700])
def idof(name):
    m = re.search(r"\[(\d+)\] button \"" + re.escape(name) + "\"", snap)
    return int(m.group(1)) if m else None
for key in ["Yedi", "Topla", "Beş", "Eşittir"]:
    i = idof(key); print("düğme", key, "id", i)
    if i is None: sys.exit("düğme bulunamadı")
    print(tool("click", id=i)); time.sleep(0.4)
snap2, _ = tool("snapshot", app="kcalc", max_nodes=300)
print("---- sonra:\n" + "\n".join(l for l in snap2.splitlines() if re.search(r"text|label", l))[:500])
p.stdin.close()
