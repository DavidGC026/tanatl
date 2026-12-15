// Event delegation for markup built from strings. An element names an action
// (`data-on-click="nav"`) and carries its arguments as escaped data attributes
// (`data-path="${escAttr(path)}"`), so a file name never becomes JavaScript
// source and the page CSP can forbid inline handlers (`script-src-attr 'none'`).
//
// Inline handlers ran on the target before any listener of its ancestors. To
// keep that order, a container calls Delegation.attach(element) before adding
// its own listeners; the document is attached here, before the page's
// scripts. Actions run from the innermost element outwards. When one stops
// propagation, the remaining listeners of the container do not run either,
// as they would not have with an inline handler. An action that returns
// false cancels the default action, as `return false` did in an inline handler.
// Only bubbling events are delegated: inline handlers never ran in the
// capture phase, so capture listeners keep running first, as before.
const Delegation=(()=>{
  const actions=new Map();
  const handled=new WeakSet();
  const types=['click','dblclick','contextmenu','auxclick','dragstart','dragover','dragleave','drop','change','input','keydown'];
  function dispatch(type,event,root){
    if(handled.has(event))return;
    handled.add(event);
    const attr='data-on-'+type;
    let node=event.target instanceof Element?event.target:event.target?.parentElement;
    for(node=node?.closest(`[${attr}]`);node;node=node.parentElement?.closest(`[${attr}]`)){
      if(root!==document&&!root.contains(node))break;
      // A disabled control never ran its inline handler.
      if(node.matches?.(':disabled'))continue;
      const name=node.getAttribute(attr),action=actions.get(name);
      if(!action){console.warn('Acción desconocida: '+name);continue;}
      try{
        const result=action(event,node);
        if(result===false)event.preventDefault();
        else if(typeof result?.catch==='function')result.catch(showAppError);
      }catch(error){showAppError(error);}
      if(event.cancelBubble){event.stopImmediatePropagation();break;}
    }
  }
  function attach(root){for(const type of types)root.addEventListener(type,event=>dispatch(type,event,root));}
  function register(map){
    for(const [name,action] of Object.entries(map)){
      if(actions.has(name))throw Error('Acción duplicada: '+name);
      actions.set(name,action);
    }
  }
  attach(document);
  return {attach,register,types,has:name=>actions.has(name)};
})();
