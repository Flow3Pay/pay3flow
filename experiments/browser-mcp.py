"""Send a sequence of tools/call inputs on stdin to a local Playwright MCP."""
import os, subprocess, sys, json
from pathlib import Path
mcp = next(Path.home().glob(".npm/_npx/*/node_modules/.bin/playwright-mcp"))
chrome = next(Path.home().glob(".cache/ms-playwright/chromium_headless_shell-*/chrome*/chrome-headless-shell"))
with subprocess.Popen([mcp,"--isolated","--headless","--no-sandbox","--executable-path",chrome,"--viewport-size","1280x720","--output-dir",os.environ['OUT']], stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as proc:
 def rpc(method,params,id=1):
    msg=dict(jsonrpc='2.0',method=method,params=params)
    if id: msg['id']=id
    print(json.dumps(msg),file=proc.stdin,flush=True)
    if id:
        for line in proc.stdout:
            r=json.loads(line)
            if r.get('id')==id: return r.get('result',r)
 rpc('initialize',dict(protocolVersion="2025-06-18",capabilities={},clientInfo=dict(name='local-browser',version='1')))
 rpc('notifications/initialized',{},None)
 for i,line in enumerate(sys.stdin,2):
    item=json.loads(line)
    response=rpc("tools/call",item,i)
    for part in response.get('content',[]):
        if part.get('type')=='text': print(part.get('text',''),flush=True)
 rpc("tools/call",dict(name='browser_close',arguments={}),100)
 proc.stdin.close()
