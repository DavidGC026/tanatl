const {el,button}=FileTools;
const titles={
  imageSimilarity:'Imágenes similares',
  contentIndex:'Buscar en documentos',
  semanticIndex:'Buscar por significado',
};
const models=[['embeddinggemma:latest','EmbeddingGemma'],['bge-m3:latest','BGE-M3']];

function field(root,label,input) {
  const row=el('label',label,'tools-field');
  row.append(input);
  root.append(row);
  return input;
}

export async function show(ctx,initialFolder,mode,compare,state={}) {
  ctx.screen(titles[mode]);
  const active=ctx.current();
  const body=ctx.body;
  const listing=el('div',undefined,'tools-results');
  const folder=state.folder || initialFolder;
  ctx.status(folder);
  ctx.action('Elegir carpeta…',async()=>{
    const path=await api.pickFolder();
    if(path&&active())await show(ctx,path,mode,compare,{...state,folder:path});
  });
  const scanImages=mode==='imageSimilarity', semantic=mode==='semanticIndex';
  const exclusions=field(body,'Excluir nombres de archivos o carpetas (separados por comas)',el('input'));
  exclusions.value=state.exclusions || '';
  let query,threshold,model;
  if(scanImages){
    threshold=field(body,'Distancia máxima por huella (0–24)',el('input'));
    threshold.type='number';
    threshold.min='0';
    threshold.max='24';
    threshold.value=state.threshold ?? '10';
    ctx.status('La puntuación representa similitud visual aproximada. Una coincidencia puede corresponder a archivos diferentes.');
  } else {
    query=field(body,semantic?'Consulta semántica':'Palabras a buscar',el('input'));
    query.type='search';
    query.maxLength=semantic?1024:2048;
    query.value=state.query || '';
  }
  if(semantic){
    model=field(body,'Modelo instalado en Ollama local',el('select'));
    for(const [id,title] of models){
      const option=el('option',title);option.value=id;model.append(option);
    }
    model.value=state.model || models[0][0];
    ctx.status('Proveedor Ollama en 127.0.0.1:11434. Antes de enviar fragmentos, Tanatl comprueba qué programa escucha en ese puerto; si no puede identificarlo como Ollama, te lo pregunta.');
  }
  if(!scanImages)body.append(privacyCriteria(active));
  const snapshot=()=>({folder,exclusions:exclusions.value,threshold:threshold?.value,query:query?.value,model:model?.value});
  let working=false;
  async function task(operation) {
    if(working || (threshold&&!threshold.reportValidity()))return;
    const settings=snapshot();
    working=true;
    listing.replaceChildren();
    try {
      const consent=semantic&&operation!=='remove'?await providerConsent():undefined;
      if(consent===null || !active())return;
      const answer=await ctx.startTask(id=>api.analyzeFiles(id,mode,folder,{operation,
        query:settings.query || '',model:settings.model || '',threshold:threshold?.valueAsNumber ?? 10,
        exclude:settings.exclusions.split(',').map(n=>n.trim()).filter(Boolean),
        ...(consent?{providerConsent:consent}:{})}),
        {background:operation==='build'});
      if(!answer || !active())return;
      if(operation==='build'){
        listing.append(el('p',answer.total+' archivos en el índice · '+answer.updated+' actualizados · '+answer.omitted+' omitidos'));
        if(answer.provider)listing.append(el('p',answer.provider));
        if(answer.providerIdentity)listing.append(el('p','Servicio: '+answer.providerIdentity));
      } else if(operation==='remove'){
        listing.append(el('p','Índice eliminado.'));
      } else if(scanImages){
        listing.append(el('p',answer.total+' imágenes vigentes · '+answer.groups.length+' grupos'));
        for(const group of answer.groups){
          const block=el('section');
          block.append(el('h4',group.reference.path),el('p',details(group.reference)),preview(group.reference.path));
          for(const match of group.matches){
            const row=el('div',undefined,'tools-controls');
            row.append(el('span',match.file.path+' · '+details(match.file)+' · '+match.score+' % de similitud'),preview(match.file.path));
            if(compare)row.append(button('Comparar lado a lado',()=>compare(
              [group.reference.path,match.file.path],()=>show(ctx,folder,mode,compare,settings))));
            block.append(row);
          }
          listing.append(block);
        }
      } else {
        listing.append(el('p',answer.matches.length+' archivos coinciden'));
        if(answer.provider)listing.append(el('p',answer.provider));
        for(const row of answer.matches){
          const block=el('section');
          block.append(el('h4',row.path),el('p',row.excerpt));
          if(row.score!==undefined)block.append(el('p','Similitud semántica · '+row.score.toLocaleString('es',{maximumFractionDigits:3})));
          block.append(button('Abrir carpeta',()=>ctx.openFolder(row.path.slice(0,row.path.lastIndexOf('/')) || '/')));
          listing.append(block);
        }
      }
    } finally {working=false;}
  }
  ctx.action('Crear o actualizar índice',async()=>{
    if(await uiConfirm('¿Crear un índice local de '+folder+'?'+(semantic?' Ollama recibirá los fragmentos.':''),{title:titles[mode]}))
      await task('build');
  });
  ctx.action(scanImages?'Buscar similitudes':'Buscar',()=>task('search'));
  if(query)query.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();task('search').catch(showAppError);}};
  ctx.action('Eliminar índice',async()=>{
    if(await uiConfirm('¿Eliminar el índice de '+folder+'? Los archivos se conservan.',{title:titles[mode]}))await task('remove');
  });
  body.append(listing);
}

// Fragments go only to a listener the core identified as Ollama. Otherwise the
// user sees who is listening and may accept that exact socket for one task.
// Returns undefined when verified, the socket key when accepted, null when declined.
async function providerConsent(){
  const id=await api.semanticProviderIdentity();
  if(id?.ok===0)throw Error(id.error);
  if(id.verified)return undefined;
  const accepted=await uiConfirm('Tanatl no pudo verificar que el servicio de 127.0.0.1:11434 sea Ollama.\n\n'+
    'Escucha: '+id.description+'\n\n'+
    'Si es un túnel, un proxy o un contenedor, los fragmentos de tus documentos podrían salir de este equipo. '+
    '¿Enviarlos a este servicio sólo durante esta tarea?',{title:'Servicio de embeddings sin verificar'});
  return accepted?id.key:null;
}

// Criteria from the core, shown as plain text so the user can review them.
function privacyCriteria(active){
  const box=el('details',undefined,'tools-privacy');
  box.append(el('summary','Qué no se indexa'));
  api.indexPrivacyCriteria().then(c=>{
    if(c?.ok===0)throw Error(c.error);
    if(!active() || !c)return;
    const list=el('ul');
    const item=text=>list.append(el('li',text));
    item(c.hidden);
    item('Nombres: '+c.names.join(', '));
    item('Nombres que contienen: '+c.nameParts.join(', '));
    item('Nombres que empiezan por: '+c.namePrefixes.join(', '));
    item('Extensiones: '+c.extensions.map(e=>'.'+e).join(', '));
    for(const rule of c.content)item(rule);
    box.append(el('p',c.guarantee),list,el('p',c.action+' Usa «Excluir nombres» para omitir otras carpetas.'));
  }).catch(error=>box.append(el('p','No se pudieron cargar los criterios · '+(error?.message||error))));
  return box;
}

function details(file){
  return file.width+' × '+file.height+' · '+file.size.toLocaleString('es')+' bytes · '+file.format.toUpperCase();
}


function preview(path){
  const shell=el('div');
  const open=button('Vista previa',async()=>{
    const result=await api.getThumb(path);
    if(!shell.isConnected)return;
    if(typeof result!=='string' || !result.startsWith('data:image/jpeg;base64,'))throw Error('Vista previa no disponible');
    const image=el('img');
    image.src=result;
    image.alt='Vista previa de '+path.split('/').pop();
    image.width=96;
    shell.replaceChildren(image,button('Ocultar vista previa',()=>shell.replaceChildren(open)));
  });
  shell.append(open);
  return shell;
}
