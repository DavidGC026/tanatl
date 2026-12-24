// «Conectar celular»: prepara esta PC, muestra el código y pide confirmar los seis dígitos.
// El código contiene una llave temporal: solo vive en esta ventana mientras está abierta.
const PhoneLink=(()=>{
  let view=null;

  function node(tag,cls,text){
    const e=document.createElement(tag);if(cls)e.className=cls;if(text!==undefined)e.textContent=text;return e;
  }
  function icon(name){const e=node('span','cc-icon');e.innerHTML=DvgIcons.action(name);e.setAttribute('aria-hidden','true');return e;}
  function checked(r){if(!r?.ok)throw Error(r?.error||'No se pudo completar la operación.');return r;}
  const clock=date=>date.toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'});

  // Un cuadro por punto y cuatro de margen, sin suavizado: así lo leen las cámaras.
  function drawCode(rows){
    const margin=4,canvas=node('canvas','pl-code'),side=rows.length+margin*2,scale=6;
    canvas.width=canvas.height=side*scale;
    canvas.setAttribute('role','img');canvas.setAttribute('aria-label','Código para el celular');
    const paint=canvas.getContext('2d');
    paint.fillStyle='#fff';paint.fillRect(0,0,canvas.width,canvas.height);paint.fillStyle='#000';
    rows.forEach((row,y)=>[...row].forEach((on,x)=>{if(on==='1')paint.fillRect((x+margin)*scale,(y+margin)*scale,scale,scale);}));
    return canvas;
  }

  function open(){
    if(view)return;
    const dialog=node('dialog','ui-dialog pl-dialog'),body=node('div','pl-body'),footer=node('div','ui-dialog-actions');
    const alert=node('p','pl-error'),prior=document.activeElement;
    alert.setAttribute('role','alert');alert.hidden=true;
    dialog.setAttribute('aria-labelledby','pl-title');
    let link=null,state=null,closed=false;

    // El aviso general quedaría detrás de este diálogo modal.
    function failed(error){if(closed)return;alert.textContent=error?.message||String(error);alert.hidden=false;}
    function button(text,action,cls='ui-dialog-cancel'){
      const b=node('button',cls,text);b.type='button';
      b.addEventListener('click',async()=>{
        if(b.getAttribute('aria-disabled')==='true')return;
        b.setAttribute('aria-disabled','true');alert.hidden=true;
        try{await action();}catch(e){failed(e);}
        b.removeAttribute('aria-disabled');
      });
      return b;
    }
    function show(title,parts,buttons,focus){
      if(closed)return;
      const heading=node('h2','',title);heading.id='pl-title';heading.tabIndex=-1;
      alert.hidden=true;
      body.replaceChildren(heading,...parts.filter(Boolean),alert);
      footer.replaceChildren(...buttons.filter(Boolean));
      (focus||heading).focus({preventScroll:true});
    }
    const close=()=>button('Cerrar',()=>dialog.close());

    // ── Qué tiene esta PC ──
    function row(name,ok,text){
      const li=node('li','pl-row');li.dataset.level=ok?'ok':'warning';
      li.append(icon(ok?'check':'warning'),node('strong','',name),node('span','',text));return li;
    }
    function phones(){
      if(!state.phones.length)return null;
      const box=node('section','pl-phones');box.append(node('h3','','Celulares conectados'));
      for(const phone of state.phones){
        const line=node('div','pl-phone'),names=node('div','cc-titles');
        names.append(node('strong','',phone.name),node('small','','Desde el '+new Date(phone.added+'T12:00').toLocaleDateString()));
        const remove=button('Quitar acceso',async()=>{
          if(!await uiConfirm(`«${phone.name}» ya no podrá entrar a esta PC.\n\nLas conexiones que tenga abiertas siguen hasta que las cierre.`,{title:'Quitar acceso',acceptLabel:'Quitar acceso'}))return;
          checked(await api.phoneRemove(phone.key));await review();
        },'nr-secondary');
        remove.setAttribute('aria-label','Quitar acceso a '+phone.name);
        line.append(icon('phone'),names,remove);box.append(line);
      }
      return box;
    }
    function desktop(){
      if(!state.desktop.installed)return null;
      const box=node('div','pl-desktop'),label=node('label','settings-option'),input=node('input'),hint=node('p','cc-facts','Podrás ver y manejar esta pantalla desde tus celulares conectados. Se activa cada vez que inicias sesión.');
      input.type='checkbox';input.setAttribute('role','switch');input.checked=state.desktop.on;
      input.addEventListener('change',async()=>{
        input.disabled=true;alert.hidden=true;
        try{state.desktop=checked(await api.desktopShare(input.checked)).desktop;}
        catch(e){failed(e);state.desktop=(await api.phoneStatus()).desktop;}
        input.checked=state.desktop.on;input.disabled=false;
      });
      label.append(input,'Compartir el escritorio');box.append(label,hint);return box;
    }
    function render(notice,good){
      const list=node('ul','pl-list'),parts=[];
      if(notice){const p=node('p',good?'pl-notice pl-good':'pl-notice',notice);p.setAttribute('role','status');parts.push(p);}
      if(state.problem){show('Conectar celular',[...parts,node('p','',state.problem),phones()],[close()]);return;}
      list.append(
        row('Acceso SSH',state.ssh,state.ssh?'Activo':state.installed?'Apagado':'Falta instalarlo'),
        row('Sesión persistente',state.tmux,state.tmux?'Lista':'Falta tmux'),
        row('Escritorio',state.desktop.installed,state.desktop.installed?'Disponible':state.desktop.supported?'Falta wayvnc':'Este escritorio no se puede compartir'));
      parts.push(list);
      if(state.command){
        parts.push(node('p','','Tanatl puede preparar lo que falta. Abrirá la terminal de abajo con esta orden, y ahí escribes tu contraseña:'),node('pre','pl-command',state.command));
      }else if(!state.ssh)parts.push(node('p','','Instala y activa OpenSSH con las herramientas de tu sistema y vuelve a revisar.'));
      parts.push(desktop(),phones());
      const prepare=state.command&&button('Preparar esta PC',async()=>{
        if(checked(await api.phonePrepare()).ready)await review();
      },state.ssh?'ui-dialog-cancel':'ui-dialog-accept');
      const start=state.ssh&&button('Mostrar código',code,'ui-dialog-accept');
      show('Conectar celular',parts,[close(),!state.command&&!state.ssh&&button('Volver a revisar',()=>review()),prepare,start],start||prepare);
    }
    async function review(notice,good){
      state=checked(await api.phoneStatus());if(!closed)render(notice,good);
    }

    // ── El código ──
    async function code(){
      show('Preparando el código…',[node('p','','Tanatl comprueba que tu celular podrá entrar.')],[close()]);
      let mine;
      try{mine=checked(await api.phoneStart());}
      catch(e){await review();failed(e);return;}
      if(closed){await api.phoneCancel(mine.id);return;}
      link=mine;
      const until=new Date(Date.now()+mine.seconds*1000);
      function waiting(){
        const steps=node('ol','pl-steps');
        for(const text of ['Abre Tanatl en tu celular y entra a la bóveda SSH.','Toca + y elige «Conectar una PC».','Apunta la cámara a este código.'])steps.append(node('li','',text));
        const help=node('div','pl-help');
        help.append(steps,node('p','cc-facts',`Vence a las ${clock(until)} y sirve una sola vez.`));
        if(state.firewall)help.append(node('p','cc-facts','Si el celular no logra entrar, el cortafuegos puede estar bloqueándolo. Permite SSH con:'),node('pre','pl-command',state.firewall));
        const box=node('div','pl-scan');box.append(drawCode(mine.picture),help);
        show('Escanea este código',[box],[button('Copiar código',()=>copyPathText(mine.text)),button('Cancelar',async()=>{await stop();await review();})]);
      }
      function asking(now){
        const number=node('p','pl-number',now.code.slice(0,3)+' '+now.code.slice(3));number.setAttribute('aria-label',[...now.code].join(' '));
        const answer=accept=>async()=>{checked(await api.phoneAnswer(mine.id,now.code,accept));};
        const reject=button('Rechazar',answer(false));
        show(`¿Conectar «${now.name}»?`,[number,node('p','','Acepta solo si tu celular muestra este mismo número. Podrá abrir una terminal y entrar a esta PC con tu usuario.')],
          [reject,button('Aceptar',answer(true),'ui-dialog-accept')],reject);
      }
      waiting();
      let version=mine.version,name='';
      while(link===mine){
        const now=checked(await api.phoneWait(mine.id,version));
        if(link!==mine)return;
        version=now.version;
        if(now.state==='waiting')waiting();
        else if(now.state==='asking'){name=now.name;asking(now);}
        else{
          link=null;
          await review({accepted:`«${name}» ya puede entrar a esta PC.`,rejected:'Rechazaste la conexión.',closed:'El código venció. Muestra otro para volver a intentarlo.'}[now.state],now.state==='accepted');
        }
      }
    }
    async function stop(){const old=link;link=null;if(old)await api.phoneCancel(old.id);}

    dialog.append(body,footer);
    dialog.addEventListener('keydown',e=>e.stopPropagation());
    dialog.addEventListener('close',()=>{
      closed=true;view=null;dialog.remove();stop().catch(showAppError);
      if(prior?.isConnected)prior.focus();
    },{once:true});
    view={
      // La orden de la terminal terminó, bien o mal.
      prepared(){if(!link)review().then(()=>{if(!closed&&state.ssh&&!state.command&&!state.phones.length)return code();}).catch(failed);}
    };
    document.body.append(dialog);
    show('Conectar celular',[node('p','','Revisando esta PC…')],[close()]);
    dialog.showModal();
    review().then(()=>{if(!closed&&state.ssh&&!state.command&&!state.problem&&!state.phones.length)return code();}).catch(failed);
  }
  return {open,prepared:()=>view?.prepared()};
})();
