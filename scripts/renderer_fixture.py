"""Renderizado local de pruebas con transporte simulado y sin acceso a la red."""
from urllib.parse import urlsplit
import sys


def renderer(browser, project, bridge=None):
    frontend = project.resolve() / 'frontend'
    source = (frontend / 'explorer.html').read_text()
    assert 'const explorerReady=init();' in source
    source = source.replace('const explorerReady=init();', 'const explorerReady=Promise.resolve();')
    page = browser.new_page() if bridge else browser.new_page(viewport={'width': 1180, 'height': 680})
    page.set_default_timeout(30000)
    page.on('pageerror', lambda error: print(str(error), file=sys.stderr))
    page.add_init_script(bridge or """window.__TAURI__ = {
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
    return page
