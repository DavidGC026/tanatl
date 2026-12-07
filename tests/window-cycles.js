// QA only. Use each explorer's shipped close path and wait for its resources.
(async ()=>{
  const {invoke}=window.__TAURI__.core;
  const label=window.__TAURI__.window.getCurrentWindow().label;
  const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  async function until(predicate,error) {
    for(let attempt=0;attempt<300;attempt++){
      if(await predicate())return;
      await sleep(40);
    }
    throw Error(error);
  }
  const close=()=>document.querySelector('.titlebar .wb .cl').click();
  const send=report=>invoke('smoke_report',{report});
  try{
    await until(()=>window.api&&typeof ct==='function'&&ct()?.entries?.some(
      entry=>entry.name==='ciclos.txt'),'La ventana no abrió la carpeta de prueba');
    if(label.startsWith('explorer-')){
      await window.__TAURI__.event.once('qa-cycle-close',close);
      await window.__TAURI__.event.emitTo('main','qa-cycle-ready',{label});
      return;
    }
    if(label!=='main')return;
    const root=ct().path;
    const last=await api.loadCfg('window-cycles-count',50);
    let ready;
    const stop=await window.__TAURI__.event.listen('qa-cycle-ready',e=>{ready=e.payload.label;});
    async function sample(phase,cycle,extra={}){
      const id=cycle+'-'+phase;
      const tasks=(await api.taskList()).tasks.filter(
        entry=>['queued','running','planning'].includes(entry.state));
      const windows=await api.explorerWindowCount();
      const cache=Object.keys(thumbCache).length;
      await send({expectClose:true,id,phase,cycle,windows,pendingTasks:tasks.length,thumbCache:cache,...extra});
      await until(async()=>await api.loadCfg('window-cycle-ack','')===id,'No llegó la muestra '+id);
    }
    const tools=(await api.toolCatalog()).tools;
    await sample('interactive',0);
    await sleep(5000);
    await sample('baseline',0,{optionalTools:tools.filter(t=>
      ['imageSimilarity','contentIndex','semanticIndex','palette','automation','git'].includes(t.id))
      .map(t=>({id:t.id,enabled:t.enabled}))});
    for(let cycle=1;cycle<=last;cycle++){
      ready=null;
      const start=window.performance.now();
      const child=await api.openWindow(root);
      await until(()=>ready===child,'La ventana secundaria no terminó de listar');
      await sample('opened',cycle,{interactiveMs:Math.round(window.performance.now()-start)});
      await window.__TAURI__.event.emitTo(child,'qa-cycle-close',{});
      await until(async()=>await api.explorerWindowCount()===1,'La ventana secundaria quedó activa');
      await sample('closed',cycle);
      if([10,25,50].includes(cycle)){
        await sleep(5000);
        await sample('settled',cycle);
      }
    }
    stop();
    await send({expectClose:true,ok:true,cycle:last,phase:'done'});
    close();
  }catch(error){
    await send({ok:false,error:String(error)});
  }
})();
