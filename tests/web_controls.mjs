// Unit exercise of the real event handlers with a small element double.
// No DOM renderer, browser, credentials, npm dependencies or service access.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';

const html=readFileSync(new URL('../web/index.html',import.meta.url),'utf8');
const js=readFileSync(new URL('../web/app.js',import.meta.url),'utf8');
class Element {
  children=[]; attributes={}; dataset={}; classList={toggle(){},remove(){},add(){}};
  append(...items){ this.children.push(...items); }
  prepend(...items){ this.children.unshift(...items); }
  replaceChildren(...items){ this.children=items; }
  setAttribute(k,v){ this.attributes[k]=v; }
  getAttribute(k){ return this.attributes[k]; }
  removeAttribute(k){ delete this.attributes[k]; }
  get firstChild(){ return this.children[0]; }
}
function ui(connected) {
  const els={};
  for(const [,id] of html.matchAll(/\bid="([^"]+)"/g)) {
    assert(!els[id]);
    els[id]=new Element();
  }
  for(const [,kind] of html.matchAll(/data-kind="([^"]+)"/g)){
    const tab=new Element(); tab.dataset.kind=kind; els.kinds.append(tab);
  }
  const calls=[];
  const document={createElement:()=>new Element(),getElementById(id){assert.ok(els[id],id);return els[id];},querySelectorAll(){return [];}};
  const context={
    document,window:{scrollTo(){}},HTMLButtonElement:Element,URL,
    setInterval(){},clearTimeout(){},setTimeout(){},
    async fetch(url,request) {
      assert.equal(url,'/api');
      const body=JSON.parse(request.body);
      calls.push(body);
      const payload={
        status:{services:['spotify','apple','tidal','youtube'].map(service=>({service,configured:connected.includes(service)})),review:0,active:1},
        load:null,import_all:{id:93},job:{id:93,route:{source:'spotify',target:'apple',kind:'playlist'},stage:'scan',
          batch:{active:0,done:0,pending:0,cancelled:0,total:0},active:true,jobs:[]}
      };
      if(!(body.op in payload))throw Error('unexpected command '+body.op);
      return {ok:true,json:async()=>payload[body.op]};
    }
  };
  runInNewContext(js,context);
  const submit=(form,submitter)=>els[form].onsubmit({preventDefault(){},submitter});
  const login=async()=>{
    els.key.value='unit-test-placeholder';
    await submit('sign');
    assert.equal(els['login-error'].textContent,'');
  };
  return {els,calls,login,submit,eval:s=>runInNewContext(s,context)};
}
test('the default submit requests playlists and likes once, without page selection or preview',async()=>{
  const {els,login,submit,calls}=ui(['apple','spotify']);
  await login();
  assert.equal(els.start.disabled,false);
  assert.equal(els.preview.hidden,true);
  assert.equal(els.kinds.children[0].getAttribute('aria-pressed'),'true');
  await Promise.all([submit('route',els.start),submit('route',els.start)]);
  assert.deepEqual(calls.filter(x=>x.op==='import_all'),[{op:'import_all',source:'spotify',target:'apple',likes:true}]);
  assert(calls.some(x=>x.op==='job'&&x.id===93));
  assert(!calls.some(x=>['preview','playlists','apply'].includes(x.op)));
  assert(!els.notice.textContent,els.notice.textContent);
});
test('the user can exclude likes or change direction without selecting playlists',async()=>{
  const {els,login,submit,calls}=ui(['youtube','tidal']);
  await login();
  els.swap.onclick();
  const checkbox=els['source-body'].children.at(-1).children[0];
  assert.equal(checkbox.checked,true);
  checkbox.checked=false;
  checkbox.onchange();
  await submit('route',els.start);
  assert.deepEqual(calls.find(x=>x.op==='import_all'),{op:'import_all',source:'tidal',target:'youtube',likes:false});
});
test('a file-only server does not request provider access',async()=>{
  const {els,login,submit,calls}=ui([]);
  await login();
  await submit('route',els.start);
  assert.deepEqual(calls.find(x=>x.op==='import_all'),{op:'import_all',source:'file',target:'file',likes:false});
});
test('clipboard parsing rejects a different provider and CSV cells escape formulas',()=>{
  const {eval:run}=ui([]);
  assert.equal(run("parseId('https://open.spotify.com/playlist/p1?si=s','spotify',true)"),'p1');
  assert.equal(run("parseId('https://music.youtube.com/playlist?list=x_Y','youtube',true)"),'x_Y');
  assert.throws(()=>run("parseId('https://open.spotify.com.example.org/playlist/x','spotify',true)"));
  assert.equal(run("csvField('=1+2')"),'"\'=1+2"');
});
