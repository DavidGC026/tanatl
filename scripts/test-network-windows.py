#!/usr/bin/env python3
"""Prueba opcional de dos vistas Chromium. Simula Tauri, el disco y los eventos."""
from pathlib import Path
import shutil

from playwright.sync_api import sync_playwright
from renderer_fixture import renderer

BRIDGE = """
const bus = new BroadcastChannel('tanatl-test');
const listeners = new Map();
bus.onmessage = e => listeners.get(e.data.name)?.({payload:e.data.payload});
const currentWindow = new Proxy({
  label:crypto.randomUUID(),
  listen:async (name,cb)=>{listeners.set(name,cb);return ()=>listeners.delete(name)}
},{get:(target,key)=>target[key]|| (async()=>()=>{})});
window.__TAURI__ = {
  window:{getCurrentWindow:()=>currentWindow},
  event:{emit:async(name,payload)=>bus.postMessage({name,payload})},
  core:{invoke:async(command,{method,args}={})=>{
    const servers=JSON.parse(localStorage.getItem('servers')||'[]');
    if(method==='netServers')return {ok:1,servers};
    if(method==='netServerRemove'){
      localStorage.setItem('servers',JSON.stringify(servers.filter(s=>s.id!==args[0])));
      return {ok:1};
    }
    if(method==='loadCfg')return args[1];
    return {ok:1};
  }}
};
"""
SETUP = """async () => {
  qp={home:'/tmp'};
  const pane=createPane(newTab(NetworkView.root));
  tabOfPane(pane).networkSection='Equipos';
  api.onCfgChanged(reloadSharedConfig);
  await NetworkView.reload();
}"""


def check(browser):
    root = Path(__file__).resolve().parents[1]
    context = browser.new_context(viewport={'width': 800, 'height': 500})
    a, b = [renderer(context, root, BRIDGE) for _ in range(2)]
    errors = []
    for page in (a, b):
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.set_default_timeout(5000)
    a.evaluate("""localStorage.setItem('servers', JSON.stringify(['smb','sshfs'].map(type=>({
      id:type,name:'Servidor '+type,host:'offline.invalid',port:type==='smb'?445:22,
      user:'test',policy:'manual',type,pins:[],recent:[]
    }))))""")
    for page in (a, b):
        page.evaluate(SETUP)
        assert page.locator('#nr-shortcuts .nr-shortcut').count() == 2
    a.locator('#nr-shortcuts .sb-add').first.click()
    a.locator('#ui-dialog').wait_for()
    a.keyboard.press('Escape')
    a.locator('#ui-dialog').wait_for(state='detached')
    assert a.locator('#nr-shortcuts .nr-shortcut').count() == 2
    a.locator('#nr-shortcuts .nr-shortcut').first.click(button='right')
    a.locator('#ctx').get_by_text('Eliminar conexión guardada').click()
    a.locator('#ui-dialog').get_by_role('button', name='Eliminar', exact=True).click()
    for page in (a, b):
        page.wait_for_function("document.querySelectorAll('#nr-shortcuts .nr-shortcut').length===1")
        assert 'sshfs' in page.locator('#nr-shortcuts').inner_text()
        assert 'Servidor smb' not in page.locator('.content').inner_text()
    b.reload()
    b.evaluate(SETUP)
    assert b.locator('#nr-shortcuts .nr-shortcut').count() == 1
    assert not errors, errors
    context.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        chromium = pw.chromium.launch(executable_path=shutil.which('chromium'))
        check(chromium)
        chromium.close()
        print('Cancelación, menú, dos ventanas y reapertura correctos con IPC simulado.')
