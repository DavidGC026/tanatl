#!/usr/bin/env python3
"""Prueba de paginación con IPC simulado. Requiere Playwright Python y Chromium."""
import json
import shutil
import sys
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright


def measure(browser, project):
    frontend = project.resolve() / 'frontend'
    source = (frontend / 'explorer.html').read_text()
    assert 'const explorerReady=init();' in source
    source = source.replace('const explorerReady=init();', 'const explorerReady=Promise.resolve();')
    page = browser.new_page(viewport={'width': 1180, 'height': 680})
    page.set_default_timeout(30000)
    page.on('pageerror', lambda error: print(str(error), file=sys.stderr))
    page.add_init_script("""window.__TAURI__ = {
        core:{invoke:async()=>({ok:1})},
        window:{getCurrentWindow:()=>new Proxy({label:'main'}, {get:(o,k)=>o[k]|| (async()=>()=>{})})},
        event:{emit:async()=>{}}
    };""")
    def serve(route):
        url = urlsplit(route.request.url)
        path = (frontend / url.path.lstrip('/')).resolve()
        if url.netloc != 'localhost' or not path.is_relative_to(frontend):
            route.abort()
        elif path.name == 'explorer.html':
            route.fulfill(content_type='text/html', body=source)
        elif path.is_file():
            route.fulfill(path=path)
        else:
            route.abort()

    page.route('**/*', serve)
    page.goto('http://localhost/explorer.html')
    page.evaluate("""async () => {
          qp={home:'/tmp'};
          const p=createPane(newTab('/tmp')),t=tabOfPane(p);
          t.vm='list';
          const items=Array.from({length:100000},(_,i)=>{
            const name='archivo-'+(100000-i)+'.txt';
            return {name,path:'/tmp/'+name,size:i,isDirectory:false,ext:'txt',modifiedMs:1};
          });
          let requests=0,bytes=0;
          api.watchFolders=async()=>[];
          api.resourcePolicy=async()=>({budget:{...perf},effective:'balanced',storageType:'ssd',windows:1});
          api.readdirPaged=async(dir,start,count)=>{
            const reply={ok:1,snapshot:1,total:items.length,entries:items.slice(start,start+count),hasMore:start+count<items.length};
            requests++;
            const wire=JSON.stringify(reply);
            bytes+=wire.length;
            return JSON.parse(wire);
          };
          const start=performance.now();
          await loadDirInto(p);
          const firstMs=performance.now()-start;
          while(p.paging)await new Promise(resolve=>setTimeout(resolve,5));
          const totalMs=performance.now()-start;
          if(t.filtered.length!==items.length||new Set(t.filtered.map(e=>e.path)).size!==items.length)
            throw Error('Incomplete fixture');
          const scroll=[];
          for(let i=1;i<=30;i++){
            p.el.scrollTop=p.el.scrollHeight*i/31;
            const before=performance.now();
            buildContent(p,true);
            void p.el.offsetHeight;
            scroll.push(performance.now()-before);
          }
          scroll.sort((a,b)=>a-b);
          const rows=p.el.querySelectorAll('.li').length;
          if(!rows)throw Error('No visible rows');
          window.result={requests,bytes,firstMs,totalMs,scrollMedianMs:scroll[15],rows,
            dom:document.querySelectorAll('*').length,images:p.imgMap.size};
        }""")
    result = page.evaluate('window.result')
    page.close()
    return result


if __name__ == '__main__':
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=shutil.which('chromium'))
        for root in sys.argv[1:] or ['.']:
            print(root, browser.version, json.dumps(measure(browser, Path(root))))
        browser.close()
