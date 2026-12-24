// «Centro de control»: estado de los servidores SSH, el NAS y las nubes guardados.
// Consulta al abrir la página o al pedirlo, nunca en segundo plano. Todo lo que
// responde un equipo entra al DOM como texto.
const ControlCenter=(()=>{
  const root='tanatl:panel';
  const isPage=path=>path===root;
  const label=()=>'Centro de control';
  const FRESH=60000;
  // id de servidor, montaje o cuenta → {busy, data}
  const servers=new Map(),nas=new Map(),spaces=new Map(),quotas=new Map();
  let checkedAt=0,running=null,detail=null;

  function node(tag,cls,text){
    const e=document.createElement(tag);if(cls)e.className=cls;if(text!==undefined)e.textContent=text;return e;
  }
  function icon(name){const e=node('span','cc-icon');e.innerHTML=DvgIcons.action(name);e.setAttribute('aria-hidden','true');return e;}
  function button(text,key,action,cls='nr-secondary'){
    const b=node('button',cls,text);b.type='button';b.dataset.key=key;
    b.addEventListener('click',()=>Promise.resolve().then(action).catch(showAppError));return b;
  }
  // Un botón «disabled» pierde el foco del teclado al repintar; repetir la acción no hace nada.
  function waiting(b,on){if(on)b.setAttribute('aria-disabled','true');}
  function checked(r){if(!r?.ok)throw Error(r?.error||'No se pudo completar la operación.');return r;}
  const size=bytes=>ComputerView.size(bytes);
  const percent=(used,total)=>total?Math.min(100,Math.round(used/total*100)):0;
  const plural=(n,one,many)=>n+' '+(n===1?one:many);
  function duration(seconds){
    const days=Math.floor(seconds/86400),hours=Math.floor(seconds/3600),minutes=Math.floor(seconds/60);
    return days?plural(days,'día','días'):hours?plural(hours,'hora','horas'):plural(minutes,'minuto','minutos');
  }

  // ── Diagnóstico ──
  function levelOf(value,warning,critical){return value>=critical?'critical':value>=warning?'warning':'ok';}
  const diskLevel=value=>levelOf(value,85,95);
  const writable=disks=>(disks||[]).filter(d=>!d.readOnly);
  function serverIssues(r){
    const issues=[],add=(level,text)=>issues.push({level,text});
    for(const a of r.arrays||[]){
      if(a.state==='degraded')add('critical',`RAID ${a.name} degradado`);
      else if(a.state==='recovering')add('warning',`RAID ${a.name} en reconstrucción${a.progress?' · '+a.progress:''}`);
    }
    for(const p of r.pools||[])if(p.health!=='ONLINE')add('critical',`ZFS ${p.name}: ${p.health}`);
    // Una imagen o un ISO de solo lectura siempre está lleno: no es una alerta.
    for(const d of writable(r.disks))if(diskLevel(d.percent)!=='ok')add(diskLevel(d.percent),`${d.mount} al ${d.percent}% · quedan ${size(d.free)}`);
    if(r.memory&&percent(r.memory.used,r.memory.total)>=90)add('warning',`Memoria al ${percent(r.memory.used,r.memory.total)}%`);
    if(r.cpus&&r.load?.[1]>r.cpus*1.5)add('warning',`Carga alta: ${r.load[1]} en ${plural(r.cpus,'núcleo','núcleos')}`);
    for(const u of r.units||[])add('warning',`Falló ${u.name}`);
    for(const c of r.containers?.items||[])if(troubled(c))add('warning',`Contenedor ${c.name}: ${c.status||c.state}`);
    return issues.sort((a,b)=>(b.level==='critical')-(a.level==='critical'));
  }
  const troubled=c=>['restarting','dead'].includes(c.state)||/\(unhealthy\)/.test(c.status);
  // El acceso pendiente no es una avería: se distingue de un equipo que no responde.
  const ACCESS=['auth','wallet','hostkey','account','denied'];
  function serverState(s){
    const entry=servers.get(s.id),r=entry?.data;
    if(!r)return {level:entry?.busy?'busy':'idle',text:entry?.busy?'Comprobando…':'Sin comprobar',issues:[]};
    if(r.ok){
      const issues=serverIssues(r),level=issues[0]?.level||'ok';
      return {level,text:{ok:'En línea',warning:'Atención',critical:'Crítico'}[level],issues};
    }
    if(ACCESS.includes(r.code))return {level:'access',text:'Requiere acceso',issues:[]};
    if(r.code==='noshell')return {level:'idle',text:'Solo archivos',issues:[]};
    if(r.code==='hostkeychanged')return {level:'critical',text:'Llave cambiada',issues:[{level:'critical',text:'La llave SSH del servidor cambió'}]};
    if(r.code==='offline'||r.code==='timeout')return {level:'critical',text:'Sin conexión',issues:[{level:'critical',text:'No responde por SSH'}]};
    return {level:'warning',text:'Sin datos',issues:[{level:'warning',text:r.error||'No se pudo comprobar'}]};
  }
  function spaceIssue(name,space){
    if(!space?.total)return null;
    const value=percent(space.total-space.free,space.total),level=diskLevel(value);
    return level==='ok'?null:{level,text:`${name} al ${value}% · quedan ${size(space.free)}`};
  }
  function shareState(server,share){return NetworkManagement.statusFor({...server,share});}
  function sharesOf(server){return [...new Set([...(server.recent||[]),...(server.pins||[]).map(p=>p.share)])];}
  function nasState(s){
    const entry=nas.get(s.id),r=entry?.data;
    if(!r)return {level:entry?.busy?'busy':'idle',text:entry?.busy?'Comprobando…':'Sin comprobar',issues:[]};
    if(!r.ok)return {level:'critical',text:'Sin conexión',issues:[{level:'critical',text:'No responde por SMB'}]};
    const issues=sharesOf(s).map(n=>spaceIssue(n,spaces.get(shareState(s,n).path)?.data)).filter(Boolean);
    const level=issues.some(i=>i.level==='critical')?'critical':issues.length?'warning':'ok';
    return {level,text:{ok:'En línea',warning:'Atención',critical:'Crítico'}[level],issues};
  }
  function accountState(a){
    const entry=quotas.get(a.name),r=entry?.data,issues=[];
    if(r?.ok&&r.total){
      const value=percent(r.used,r.total),level=levelOf(value,90,98);
      if(level!=='ok')issues.push({level,text:`Al ${value}% de su capacidad`});
    }
    for(const p of CloudSync.pairs)if(p.account===a.name&&p.error)issues.push({level:'warning',text:`${folder(p)}: ${p.error}`});
    if(r&&!r.ok)issues.push({level:'warning',text:r.error});
    if(!r&&!issues.length)return {level:entry?.busy?'busy':'idle',text:entry?.busy?'Comprobando…':'Sin comprobar',issues};
    const level=issues.some(i=>i.level==='critical')?'critical':issues.length?'warning':'ok';
    return {level,text:{ok:'Conectada',warning:'Atención',critical:'Casi llena'}[level],issues};
  }
  const folder=p=>p.local.split('/').pop();
  const sshServers=()=>NetworkView.servers.filter(s=>s.type==='sshfs');
  const smbServers=()=>NetworkView.servers.filter(s=>s.type==='smb');
  // NFS, WebDAV y lo que monta el sistema no pertenecen a un equipo guardado.
  function otherMounts(){
    const own=new Set(smbServers().flatMap(s=>sharesOf(s).map(n=>shareState(s,n).path)));
    return NetworkManagement.mounts.filter(m=>!own.has(m.path)&&!['sshfs','fuse.sshfs','sftp'].includes(m.type));
  }
  // Un renglón por equipo, primero los críticos.
  function problems(){
    const all=[];
    const collect=(name,issues,open)=>{if(issues.length)all.push({name,issues,open,level:issues.some(i=>i.level==='critical')?'critical':'warning'});};
    for(const s of sshServers())collect(s.name,serverState(s).issues,()=>showDetail(s));
    for(const s of smbServers())collect(s.name,nasState(s).issues,()=>NetworkView.enter(focusedPane(),s));
    for(const m of otherMounts())collect(m.name,[spaceIssue('Espacio',spaces.get(m.path)?.data)].filter(Boolean),()=>nav(m.path));
    if(CloudSync.enabled)for(const a of CloudSync.accounts)collect(a.name,accountState(a).issues,openCloud);
    return all.sort((a,b)=>(b.level==='critical')-(a.level==='critical'));
  }
  const countIssues=rows=>rows.reduce((n,row)=>n+row.issues.length,0);

  // ── Consultas ──
  // El núcleo atiende tres conexiones SSH a la vez; se deja una para el usuario.
  async function pool(jobs){
    const next=async()=>{while(jobs.length)await jobs.shift()();};
    await Promise.all([next(),next()]);
  }
  async function probe(map,key,request){
    if(map.get(key)?.busy)return;
    const entry={busy:true,data:map.get(key)?.data};map.set(key,entry);redraw();
    try{entry.data=await request();}
    catch(e){entry.data={ok:0,error:e?.message||String(e)};}
    entry.busy=false;redraw();
  }
  const checkServer=(s,quiet=true)=>probe(servers,s.id,()=>api.serverHealth(s.id,{expectedEpoch:s.expectedEpoch,quiet}));
  function check(manual){
    return running||=(async()=>{
      try{
        // Los accesos y montajes pudieron cambiar en otra ventana o en el sistema.
        if(manual)await NetworkView.reload();
        await Promise.all([NetworkManagement.refresh(),CloudSync.enabled?CloudSync.load():null]);
        const saved=new Set(NetworkView.servers.map(s=>s.id)),paths=new Set(NetworkManagement.mounts.map(m=>m.path));
        for(const map of [servers,nas])for(const id of map.keys())if(!saved.has(id))map.delete(id);
        for(const path of spaces.keys())if(!paths.has(path))spaces.delete(path);
        const accounts=new Set(CloudSync.accounts.map(a=>a.name));
        for(const name of quotas.keys())if(!accounts.has(name))quotas.delete(name);
        // «Manual» significa no contactar al equipo sin que el usuario lo pida.
        const allowed=s=>manual||s.policy!=='manual';
        const mounts=[...smbServers().flatMap(s=>sharesOf(s).map(n=>shareState(s,n)).filter(m=>m.state==='connected').map(m=>m.path)),...otherMounts().map(m=>m.path)];
        await pool([
          ...sshServers().filter(allowed).map(s=>()=>checkServer(s)),
          ...smbServers().filter(allowed).map(s=>()=>probe(nas,s.id,()=>api.netProbe({type:'smb',host:s.host,port:s.port}))),
          ...[...new Set(mounts)].map(path=>()=>probe(spaces,path,()=>api.netSpace(path))),
          ...(CloudSync.enabled?CloudSync.accounts:[]).map(a=>()=>probe(quotas,a.name,()=>api.cloudUsage(a.name)))
        ]);
        checkedAt=Date.now();
      }finally{running=null;redraw();}
    })();
  }
  async function load(pane){
    paint(pane);
    if(Date.now()-checkedAt>FRESH)await check(false);
  }
  const refresh=()=>check(true);

  // ── Acciones ──
  async function terminal(s){
    const r=await api.serverTerminal(s.id,s.name,{expectedEpoch:s.expectedEpoch,persistent:settings.persistentTerminal!==false});
    if(r?.code==='hostkey')return connect(s,()=>terminal(s));
    checked(r);
  }
  function connect(s,then=()=>checkServer(s,false)){
    if(document.querySelector('.network-modal'))throw Error('Termina la conexión pendiente antes de iniciar otra.');
    // El acceso guardado pudo cambiar en el diálogo: se busca de nuevo al terminar.
    return showServerDialog(s,()=>then(NetworkView.servers.find(x=>x.id===s.id)||s));
  }
  async function unlock(s){
    await checkServer(s,false);
    if(['auth','hostkey','account'].includes(servers.get(s.id)?.data?.code))await connect(s);
  }
  // Tras añadir un equipo se vuelve aquí y se comprueba, sin saltar a sus archivos.
  async function added(){
    await running;await check(false);
    for(const s of sshServers())if(!servers.has(s.id))await checkServer(s,false);
  }
  async function openCloud(){
    const pane=focusedPane();
    await navPane(panes.indexOf(pane),NetworkView.root);
    await NetworkView.section(pane,'Nube');
  }
  async function enableCloud(){
    checked(await api.cloudSetEnabled(true));
    await CloudSync.refresh();await CloudSync.load();redraw();
    if(!CloudSync.accounts.length&&!CloudSync.accountError)CloudSync.setup();else await check(false);
  }

  // ── Vista ──
  const SYMBOL={ok:'check',warning:'warning',critical:'warning',access:'lock',busy:'refresh',idle:'more'};
  function pill(state){
    const e=node('span','cc-pill');e.dataset.level=state.level;e.append(icon(SYMBOL[state.level]),node('span','',state.text));return e;
  }
  function meter(name,value,text,level){
    const box=node('div','cc-meter'),head=node('div','cc-meter-head'),bar=node('div','cc-bar'),fill=node('span');
    const caption=node('span','',name);caption.title=name;
    head.append(caption,node('strong','',text));
    box.dataset.level=level;
    if(value===null){box.classList.add('unknown');box.append(head,bar);return box;}
    bar.setAttribute('role','meter');bar.setAttribute('aria-label',name);
    bar.setAttribute('aria-valuemin','0');bar.setAttribute('aria-valuemax','100');bar.setAttribute('aria-valuenow',String(value));bar.setAttribute('aria-valuetext',text);
    fill.style.width=value+'%';bar.append(fill);box.append(head,bar);return box;
  }
  function spaceMeter(name,space){
    if(!space?.total)return meter(name,null,space?.error?'Sin dato':'…','ok');
    const value=percent(space.total-space.free,space.total);
    const m=meter(name,value,`${size(space.free)} libres de ${size(space.total)}`,diskLevel(value));return m;
  }
  function card(key,symbol,name,subtitle,state){
    const box=node('article','cc-card'),head=node('header'),titles=node('div','cc-titles'),image=node('span','cc-symbol');
    box.dataset.level=state.level;box.setAttribute('aria-label',name+' · '+state.text);
    image.innerHTML=DvgIcons.asset(symbol);
    titles.append(node('h3','',name),node('small','',subtitle));
    head.append(image,titles,pill(state));box.append(head);return box;
  }
  const keyed=(box,key)=>key&&[...box.querySelectorAll('[data-key]')].find(b=>b.dataset.key===key);
  function issueList(issues,limit=3){
    const list=node('ul','cc-issues');
    for(const i of issues.slice(0,limit)){const li=node('li');li.dataset.level=i.level;li.append(icon('warning'),node('span','',i.text));list.append(li);}
    if(issues.length>limit)list.append(node('li','cc-more',`y ${issues.length-limit} más en Detalles`));
    return list;
  }
  function actions(...buttons){const row=node('div','cc-actions');row.append(...buttons.filter(Boolean));return row;}
  const fullest=disks=>writable(disks).reduce((a,b)=>a&&a.percent>=b.percent?a:b,null);
  function vitals(r){
    const box=node('div','cc-vitals'),disk=fullest(r.disks),memory=r.memory&&percent(r.memory.used,r.memory.total);
    box.append(
      r.cpu===null?meter('CPU',null,'Sin dato','ok'):meter('CPU',Math.round(r.cpu),Math.round(r.cpu)+'%',levelOf(r.cpu,90,101)),
      r.memory?meter('Memoria',memory,memory+'%',levelOf(memory,90,101)):meter('Memoria',null,'Sin dato','ok'),
      disk?meter(disk.mount==='/'?'Disco':'Disco '+disk.mount,disk.percent,disk.percent+'%',diskLevel(disk.percent)):meter('Disco',null,'Sin dato','ok'));
    return box;
  }
  function serverCard(s){
    const state=serverState(s),entry=servers.get(s.id),r=entry?.data;
    const box=card(s.id,'server',s.name,s.user+'@'+s.host,state);
    if(entry?.busy)box.setAttribute('aria-busy','true');
    if(r?.ok){
      box.append(vitals(r));
      const running=r.containers&&!r.containers.denied?r.containers.items.filter(c=>c.state==='running').length:null;
      const facts=[r.os,r.uptime!==null&&'Activo '+duration(r.uptime),running!==null&&plural(running,'contenedor activo','contenedores activos'),r.reboot&&'Reinicio pendiente'].filter(Boolean);
      if(facts.length)box.append(node('p','cc-facts',facts.join(' · ')));
      if(state.issues.length)box.append(issueList(state.issues));
    }else if(r){
      box.append(node('p','cc-facts',r.error||'No se pudo comprobar este servidor.'));
    }else box.append(node('p','cc-facts',entry?.busy?'Leyendo CPU, memoria, discos y servicios…':running?'En espera…':'Su conexión es manual: compruébalo cuando lo necesites.'));
    let main=button('Detalles',s.id+'/main',()=>showDetail(s),'nr-primary');
    if(!r?.ok){
      main=state.level==='access'
        ?button(r.code==='wallet'?'Desbloquear llavero':'Conectar',s.id+'/main',()=>r.code==='wallet'?unlock(s):connect(s),'nr-primary')
        :button('Comprobar',s.id+'/main',()=>checkServer(s),'nr-primary');
      waiting(main,entry?.busy===true);
    }
    box.append(actions(main,button('Terminal',s.id+'/terminal',()=>terminal(s)),button('Archivos',s.id+'/files',()=>NetworkView.enter(focusedPane(),s))));
    return box;
  }
  function nasCard(s){
    const state=nasState(s),shares=sharesOf(s),box=card(s.id,'network',s.name,s.host+' · SMB',state);
    const rows=node('div','cc-shares');
    for(const name of shares.slice(0,5)){
      const st=shareState(s,name),b=button('',s.id+'/'+name,()=>NetworkView.openShare(s,name),'cc-share');
      b.title='Abrir '+name;
      if(st.state==='connected')b.append(spaceMeter(name,spaces.get(st.path)?.data));
      else b.append(meter(name,null,'Sin montar','ok'));
      rows.append(b);
    }
    if(shares.length)box.append(rows);
    if(shares.length>5)box.append(node('p','cc-facts',`y ${shares.length-5} carpetas más`));
    if(!shares.length)box.append(node('p','cc-facts','Abre una carpeta compartida para ver su espacio aquí.'));
    box.append(actions(button('Abrir NAS',s.id+'/open',()=>NetworkView.enter(focusedPane(),s),'nr-primary')));
    return box;
  }
  function mountCard(m){
    const entry=spaces.get(m.path),issue=spaceIssue(m.name,entry?.data);
    const box=card(m.path,'network',m.name,String(m.type).toUpperCase()+' · '+m.path,{level:issue?.level||'ok',text:issue?'Atención':'Conectada'});
    box.append(spaceMeter('Espacio',entry?.data),actions(button('Abrir',m.path+'/open',()=>nav(m.path),'nr-primary')));
    return box;
  }
  function cloudCard(a){
    const state=accountState(a),entry=quotas.get(a.name),r=entry?.data,pairs=CloudSync.pairs.filter(p=>p.account===a.name);
    const box=card(a.name,'folder-favorite',a.name,a.provider==='drive'?'Google Drive':'Nextcloud / WebDAV',state);
    box.querySelector('.cc-symbol').replaceChildren(icon('cloud'));
    if(entry?.busy)box.setAttribute('aria-busy','true');
    if(r?.ok){
      if(r.total)box.append(meter('Almacenamiento',percent(r.used,r.total),`${size(r.used)} de ${size(r.total)}`,levelOf(percent(r.used,r.total),90,98)));
      else box.append(node('p','cc-facts',r.used===null?'El servicio no informa su espacio.':`${size(r.used)} usados · sin límite informado`));
      if(r.trashed)box.append(node('p','cc-facts',`${size(r.trashed)} en la papelera`));
    }
    if(state.issues.length)box.append(issueList(state.issues));
    const rows=node('div','cc-shares');
    for(const p of pairs.slice(0,4)){
      const row=node('div','cc-row'),text=node('div','cc-titles'),busy=CloudSync.busy(p);
      text.append(node('strong','',folder(p)),node('small','',busy?'Sincronizando…':p.lastSuccess?'Sincronizada '+new Date(p.lastSuccess*1000).toLocaleString():'Sin sincronizar'));
      const run=button('Sincronizar','sync/'+p.id,()=>CloudSync.sync(p));run.disabled=busy;run.setAttribute('aria-label','Sincronizar '+folder(p));
      row.append(text,run);rows.append(row);
    }
    if(pairs.length)box.append(rows);
    box.append(actions(pairs.length?button('Administrar',a.name+'/manage',openCloud,'nr-primary'):button('Vincular carpeta',a.name+'/link',()=>CloudSync.add(a.name),'nr-primary')));
    return box;
  }
  function section(wrap,title,add,cards,empty){
    const head=node('div','cc-section'),h=node('h2','',title);head.append(h);if(add)head.append(add);wrap.append(head);
    if(!cards.length){const box=node('div','cc-empty');box.append(...empty);wrap.append(box);return;}
    const grid=node('div','cc-grid');grid.append(...cards);wrap.append(grid);
  }
  function overview(){
    const rows=problems(),count=countIssues(rows),box=node('section','cc-overview'),text=node('div','cc-overview-text');
    const targets=[...sshServers().map(serverState),...smbServers().map(nasState),...(CloudSync.enabled?CloudSync.accounts.map(accountState):[])];
    const known=targets.filter(s=>!['busy','idle','access'].includes(s.level)).length,access=targets.filter(s=>s.level==='access').length;
    const level=rows[0]?.level==='critical'?'critical':count?'warning':running&&!known?'busy':known?'ok':'idle';
    const title=count?plural(count,'asunto por revisar','asuntos por revisar')
      :level==='busy'?'Comprobando tus equipos…':level==='ok'?(known===targets.length?'Todo en orden':'Sin problemas en lo comprobado'):'Conecta tus equipos';
    const facts=targets.length?[`${known} de ${targets.length} comprobados`,access&&plural(access,'requiere acceso','requieren acceso'),checkedAt&&!running&&'a las '+new Date(checkedAt).toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'})]:['Aquí verás el estado de tus servidores, tu NAS y tus nubes'];
    box.dataset.level=level;box.setAttribute('role','status');
    const badge=node('span','cc-badge');badge.append(icon(SYMBOL[level]));
    text.append(node('strong','',title),node('span','',facts.filter(Boolean).join(' · ')));
    box.append(badge,text);
    if(!count)return [box];
    const list=node('div','cc-attention');
    for(const row of rows.slice(0,6)){
      const b=button('','issue/'+row.name,row.open,'cc-attention-item');b.dataset.level=row.level;
      b.append(icon('warning'),node('strong','',row.name),node('span','',row.issues.slice(0,3).map(i=>i.text).join(' · ')+(row.issues.length>3?` · y ${row.issues.length-3} más`:'')),icon('chevronRight'));list.append(b);
    }
    if(rows.length>6)list.append(node('p','cc-facts',`y ${rows.length-6} más en las tarjetas`));
    return [box,list];
  }
  function paint(pane){
    if(!isPage(tabOfPane(pane)?.path))return;
    const focused=pane.el.contains?.(document.activeElement)?document.activeElement.dataset.key:null;
    const wrap=node('div','nr-page cc-page'),top=node('header','nr-heading');
    const reload=button(running?'Comprobando…':'Comprobar ahora','refresh',refresh,'nr-primary');waiting(reload,!!running);
    const phone=button('Conectar celular','phone',()=>PhoneLink.open());phone.prepend(icon('phone'));phone.classList.add('cc-phone');
    const tools=node('div','cc-actions');tools.append(phone,reload);top.append(node('h1','',label()),tools);
    wrap.append(top,...overview());
    const addServer=type=>()=>showServerDialog(null,added,null,{type});
    section(wrap,'Servidores',button('＋ Servidor','add/ssh',addServer('sshfs')),sshServers().map(serverCard),
      [node('p','','Añade un servidor por SSH para ver su CPU, memoria, discos, servicios y contenedores. No se instala nada en él.'),button('Añadir servidor','add/ssh-first',addServer('sshfs'),'nr-primary')]);
    section(wrap,'NAS y carpetas de red',button('＋ NAS','add/smb',addServer('smb')),[...smbServers().map(nasCard),...otherMounts().map(mountCard)],
      [node('p','','Añade tu NAS por SMB para vigilar el espacio de sus carpetas compartidas.'),button('Añadir NAS','add/smb-first',addServer('smb'),'nr-primary')]);
    const cloud=CloudSync.enabled;
    section(wrap,'Google Drive y Nextcloud',cloud?button('＋ Cuenta','add/cloud',()=>CloudSync.setup()):null,cloud?CloudSync.accounts.map(cloudCard):[],
      cloud?[node('p','',CloudSync.accountError||'Conecta una cuenta para ver su espacio y sincronizar carpetas.'),button('Conectar cuenta','add/cloud-first',()=>CloudSync.setup(),'nr-primary')]
        :[node('p','','La nube está desactivada. Actívala para ver el espacio de tus cuentas y sincronizar carpetas.'),button('Activar la nube','cloud/enable',enableCloud,'nr-primary')]);
    pane.el.replaceChildren(wrap);
    keyed(wrap,focused)?.focus({preventScroll:true});
  }
  function redraw(){
    for(const pane of panes)if(isPage(tabOfPane(pane)?.path))paint(pane);
    if(isPage(ct()?.path))updStat();
    detail?.update();
  }
  function status(){
    const count=countIssues(problems());
    return running?'Comprobando equipos…':count?plural(count,'asunto por revisar','asuntos por revisar'):label();
  }

  // ── Detalle de un servidor ──
  function table(title,columns,rows){
    const t=node('table','cc-table'),head=node('thead'),body=node('tbody'),tr=node('tr');
    t.append(node('caption','',title));for(const c of columns){const th=node('th','',c);th.scope='col';tr.append(th);}
    head.append(tr);
    for(const cells of rows){const row=node('tr');for(const c of cells){const td=node('td');td.append(c);row.append(td);}body.append(row);}
    t.append(head,body);return t;
  }
  function showDetail(server){
    if(detail)return;
    const dialog=node('dialog','ui-dialog cc-dialog'),prior=document.activeElement,body=node('div','cc-detail');
    dialog.setAttribute('aria-label','Detalles de '+server.name);
    const current=()=>NetworkView.servers.find(s=>s.id===server.id)||server;
    let log=null,working='';
    const footer=node('div','ui-dialog-actions');
    const again=button('Comprobar','check',()=>checkServer(current()),'ui-dialog-cancel');
    footer.append(again,button('Terminal','terminal',async()=>{dialog.close();await terminal(current());},'ui-dialog-cancel'),button('Cerrar','close',()=>dialog.close(),'ui-dialog-accept'));
    async function readLog(kind,name){
      log={kind,name,text:'Leyendo el registro…'};const mine=log;render();
      try{const r=checked(await api.serverLog(server.id,kind,name,{expectedEpoch:current().expectedEpoch}));mine.text=r.log||'El registro está vacío.';}
      catch(e){mine.text=e.message||String(e);}
      if(log===mine&&dialog.open){render();const pre=body.querySelector('pre');pre.scrollTop=pre.scrollHeight;}
    }
    async function restart(kind,name){
      const what=kind==='unit'?'el servicio':'el contenedor';
      if(!await uiConfirm(`Se reiniciará ${what} «${name}» en ${server.name}. Quienes lo estén usando perderán la conexión un momento.`,{title:'Reiniciar',acceptLabel:'Reiniciar'}))return;
      working=`Reiniciando ${name}…`;render();
      try{checked(await api.serverRestart(server.id,kind,name,{expectedEpoch:current().expectedEpoch}));}
      // El aviso general quedaría detrás de este diálogo modal.
      catch(e){working=e.message||String(e);render();return;}
      working=`${name} se reinició.`;render();await checkServer(current());
    }
    const tools=(kind,name)=>{
      const row=node('div','cc-tools'),busy=/^Reiniciando/.test(working);
      const view=button('Registro','log/'+name,()=>readLog(kind,name)),again=button('Reiniciar','restart/'+name,()=>restart(kind,name));
      view.setAttribute('aria-label','Registro de '+name);again.setAttribute('aria-label','Reiniciar '+name);again.disabled=busy;row.append(view,again);return row;
    };
    function render(){
      const focused=body.contains(document.activeElement)?document.activeElement.dataset.key:null,scroll=body.scrollTop;
      const s=current(),r=servers.get(s.id)?.data,state=serverState(s),parts=[];
      const busy=servers.get(s.id)?.busy===true;again.setAttribute('aria-disabled',String(busy));again.textContent=busy?'Comprobando…':'Comprobar';
      const head=node('header','cc-detail-head'),titles=node('div','cc-titles');
      titles.append(node('h2','',log?log.name:s.name),node('small','',log?'Últimas 200 líneas · '+s.name:[s.user+'@'+s.host,r?.ok&&r.os,r?.ok&&r.kernel].filter(Boolean).join(' · ')));
      if(log){
        head.append(button('‹ Volver','back',()=>{log=null;render();}),titles,button('Copiar','copy',()=>copyPathText(log.text)));
        const pre=node('pre','cc-log',log.text);pre.tabIndex=0;pre.setAttribute('aria-label','Registro de '+log.name);parts.push(head,pre);
      }else{
        head.append(titles,pill(state));parts.push(head);
        if(working){const p=node('p','cc-facts',working);p.setAttribute('role','status');parts.push(p);}
        if(!r?.ok)parts.push(node('p','cc-facts',r?.error||'Todavía no se ha comprobado este servidor.'));
        else{
          parts.push(vitals(r));
          const load=r.load?.length?`Carga ${r.load.join(' · ')}${r.cpus?' en '+plural(r.cpus,'núcleo','núcleos'):''}`:'';
          const memory=r.memory?`${size(r.memory.used)} de ${size(r.memory.total)} de memoria`:'';
          const swap=r.swap?`${size(r.swap.used)} de ${size(r.swap.total)} de intercambio`:'';
          parts.push(node('p','cc-facts',[r.uptime!==null&&'Activo '+duration(r.uptime),load,memory,swap,r.reboot&&'Reinicio pendiente'].filter(Boolean).join(' · ')));
          if(r.partial)parts.push(node('p','cc-facts','El servidor no terminó de responder: faltan datos.'));
          if(state.issues.length)parts.push(issueList(state.issues,50));
          if(r.units===null)parts.push(node('p','cc-facts','Este equipo no usa systemd: no se pueden listar sus servicios.'));
          else if(r.units.length)parts.push(table('Servicios con fallos',['Servicio','Descripción',''],r.units.map(u=>[u.name,u.description,tools('unit',u.name)])));
          if(r.containers?.denied)parts.push(node('p','cc-facts',`${s.user} no tiene permiso para usar ${r.containers.engine}. Añádelo a su grupo para ver los contenedores.`));
          else if(r.containers?.items.length)parts.push(table('Contenedores',['Nombre','Estado','Imagen',''],[...r.containers.items].sort((a,b)=>troubled(b)-troubled(a)||natCmp(a.name,b.name)).map(c=>[c.name,c.status||c.state,c.image,tools(r.containers.engine,c.name)])));
          if(r.disks.length)parts.push(table('Discos',['Montaje','Uso','Libre','Total','Dispositivo'],r.disks.map(d=>[d.mount+(d.readOnly?' · solo lectura':''),meterCell(d),size(d.free),size(d.total),d.device])));
          const raid=[...r.arrays.map(a=>[a.name,a.level||'—',{ok:'Correcto',degraded:'Degradado',recovering:'Reconstruyendo',checking:'Verificando'}[a.state]+(a.progress?' · '+a.progress:'')]),...r.pools.map(p=>[p.name,'ZFS',p.health])];
          if(raid.length)parts.push(table('Arreglos de discos',['Nombre','Tipo','Estado'],raid));
        }
      }
      body.replaceChildren(...parts);body.scrollTop=scroll;
      if(focused)(keyed(body,focused)||body.querySelector('[data-key]'))?.focus({preventScroll:true});
    }
    function meterCell(d){return meter(d.mount,d.percent,d.percent+'%',d.readOnly?'ok':diskLevel(d.percent));}
    dialog.append(body,footer);
    dialog.addEventListener('keydown',e=>e.stopPropagation());
    dialog.addEventListener('close',()=>{detail=null;dialog.remove();keyed(document,prior?.dataset?.key)?.focus();},{once:true});
    // Con el registro abierto, una comprobación terminada no debe mover su lectura.
    detail={update(){if(!log)render();}};
    document.body.append(dialog);render();dialog.showModal();
  }
  return {root,isPage,label,load,refresh,paint,redraw,status,serverIssues,showDetail};
})();
