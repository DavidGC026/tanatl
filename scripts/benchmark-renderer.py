#!/usr/bin/env python3
"""Prueba de paginación con IPC simulado. Requiere Playwright Python y Chromium."""
import json
import shutil
import sys
from pathlib import Path
from renderer_fixture import renderer

from playwright.sync_api import sync_playwright


def measure(browser, project):
    page = renderer(browser, project)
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
          const scroll=[],recycled=[];
          for(let i=1;i<=30;i++){
            const old=p.el.querySelector('.li');
            p.el.scrollTop=p.el.scrollHeight*i/31;
            const before=performance.now();
            buildContent(p,true);
            void p.el.offsetHeight;
            scroll.push(performance.now()-before);
            const rows=[...p.el.querySelectorAll('.li')];
            const section=VirtualFolders.visible(p.layout,p.el.scrollTop,p.el.clientHeight)[0];
            if(rows.length!==section.items.length || rows.some((row,j)=>row.dataset.path!==section.items[j].path ||
              row.querySelector('.ln').textContent!==section.items[j].name))throw Error('Stale visible row');
            recycled.push(old===rows[0]);
          }
          scroll.sort((a,b)=>a-b);
          const rows=p.el.querySelectorAll('.li').length;
          if(!rows)throw Error('No visible rows');
          const current=p.el.querySelector('.li');
          current.click();
          if(!t.sel.has(current.dataset.path))throw Error('Stale selection');
          window.result={requests,bytes,firstMs,totalMs,scrollMedianMs:scroll[15],recycled:recycled.filter(Boolean).length,rows,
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
