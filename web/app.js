const $ = id => document.getElementById(id);
const names = {spotify:'Spotify', apple:'Apple Music', youtube:'YouTube', tidal:'TIDAL', file:'Tệp CSV'};
const services = Object.keys(names).filter(s => s !== 'file');
const kinds = {playlist:'Playlist', likes:'Bài yêu thích', artists:'Nghệ sĩ yêu thích'};
const phases = {
  read:'Đọc nguồn', match:'Ghép bản thu', review:'Chờ duyệt', create:'Chuẩn bị tạo',
  creating:'Đang tạo playlist', new_unknown:'Cần xác minh playlist', check:'Kiểm tra đích',
  apply:'Đang chuyển', verify:'Xác minh', recheck:'Đối chiếu lại', uncertain:'Cần đối chiếu',
  conflict:'Khác thứ tự', done:'Hoàn tất', cancelled:'Đã dừng'
};
const runnable = ['read','match','check','apply','verify','recheck','create'];
const icons = {
  wave:'M2 10v4m4-8v12m4-15v18m4-13v8m4-11v14m4-9v4',
  lock:'M6 10h12a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2Zm1 0V8a5 5 0 0 1 10 0v2m-5 4v3',
  eye:'M2 12Q12-4 22 12 12 28 2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  right:'M4 12h16m-6-6 6 6-6 6', left:'M20 12H4m6 6-6-6 6-6',
  swap:'M3 7h18l-4-4m4 14H3l4 4', layers:'m2 8 10-5 10 5-10 5L2 8Zm0 4 10 5 10-5M2 16l10 5 10-5',
  play:'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0Zm-12-4 6 4-6 4Z',
  sync:'M3 10a9 9 0 0 1 16-4l2 3m0-5v5h-5m5 5a9 9 0 0 1-16 4l-2-3m0 5v-5h5',
  link:'M10 13a5 5 0 0 0 7 .5l3-3a5 5 0 0 0-7-7L11 5m3 6a5 5 0 0 0-7-.5l-3 3a5 5 0 0 0 7 7L13 19',
  upload:'M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4M12 16V3m-5 5 5-5 5 5',
  download:'M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4M12 3v13m-5-5 5 5 5-5',
  plus:'M12 5v14M5 12h14', tick:'m4 12 5 5L20 6'
};
// Paths are local constants. Provider metadata is always rendered as text.
const logos = {
  spotify:'<circle cx="18" cy="18" r="18" fill="#1ed760"/><path d="M7 13q12-4 23 1.4M8 18q11-3 20 1.8M10 23q8-2 15 1.5" fill="none" stroke="#132019" stroke-width="2.6" stroke-linecap="round"/>',
  apple:'<rect width="36" height="36" rx="9" fill="#fb3854"/><path fill="white" d="M14 10 27 7v16c0 5-8 6-8 2 0-2 2-3 6-3.5v-10l-9 2v12c0 5-8 6-8 2 0-2 2-3 6-3.5Z"/>',
  youtube:'<circle cx="18" cy="18" r="18" fill="#f21e28"/><circle cx="18" cy="18" r="11.2" stroke="white" fill="none" stroke-width="1.4"/><path d="M15 12.5 24 18l-9 5.5Z" fill="white"/>',
  tidal:'<rect width="36" height="36" rx="9" fill="#17171a"/><path fill="white" d="m4 14 4.6-4.6 4.6 4.6-4.6 4.6Zm9.4 0L18 9.4l4.6 4.6-4.6 4.6Zm9.4 0 4.6-4.6L32 14l-4.6 4.6Zm-9.4 9.4 4.6-4.6 4.6 4.6L18 28Z"/>',
  file:'<rect width="36" height="36" rx="9" fill="#e4ede3"/><path d="M10 7h11l5 5v17H10zM21 7v6h5M10 17h16M10 23h16M18 17v12" stroke="#277158" stroke-width="1.8" fill="none" stroke-linejoin="round"/>'
};
function el(tag, value='', cls='') {
  const e=document.createElement(tag);
  e.className=cls;
  if(value!==null && value!==undefined)e.textContent=value;
  return e;
}
function box(cls,...children) {
  const d=el('div','',cls);
  d.append(...children);
  return d;
}
function icon(key) {
  const span=el('span');
  span.dataset.icon=key;
  span.innerHTML='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="'+icons[key]+'"/></svg>';
  return span;
}
function logo(service) {
  const span=el('span','', 'service');
  span.title=names[service];
  span.innerHTML='<svg viewBox="0 0 36 36" aria-hidden="true">'+logos[service]+'</svg>';
  return span;
}
function copy(title, detail) { return box('copy',el('strong',title),el('small',detail)); }
function art(id) {
  const n=Array.from(String(id)).reduce((n,c)=>n+c.codePointAt(0),0);
  return el('i','','art a'+n%5);
}
function input(label,placeholder='',value='') {
  const field=el('input');
  field.setAttribute('aria-label',label);
  field.placeholder=placeholder;
  field.value=value;
  return field;
}
function link(label,href) {
  const a=el('a',label);
  a.target='_blank';
  a.rel='noreferrer noopener';
  a.href=href;
  return a;
}
function duration(n) { return Math.floor(n/60)+':'+String(n%60).padStart(2,'0'); }
const total = n => Number(n).toLocaleString('vi-VN');
let timer;
function say(value) {
  clearTimeout(timer);
  $('notice').textContent=value;
  $('notice').hidden=!value;
  if(value) timer=setTimeout(()=>say(''),6000);
}
function action(fn) {
  return async e=>{
    e?.preventDefault();
    const b=e?.submitter || (e?.currentTarget instanceof HTMLButtonElement ? e.currentTarget : null);
    if(b?.getAttribute('aria-busy'))return;
    b?.setAttribute('aria-busy','true');
    try { await fn(e); }
    catch(err) { say(err.message); }
    finally { b?.removeAttribute('aria-busy'); }
  };
}
function btn(label,fn,cls='',symbol='') {
  const b=el('button',label,cls);
  b.type='button';
  b.onclick=action(fn);
  if(symbol)b.prepend(icon(symbol));
  return b;
}
function empty(symbol,title,detail,cta='Chuyển nhạc',page='transfer') {
  const node=box('box empty',box('iconbox',icon(symbol)),el('h2',title),el('p',detail));
  if(cta)node.append(btn(cta,()=>go(page),'primary'));
  return node;
}
function ask(title,children,confirm='Xác nhận') {
  const d=$('dialog');
  $('dialog-title').textContent=title;
  $('dialog-body').replaceChildren(...children);
  $('confirm').textContent=confirm;
  d.returnValue='cancel';
  d.showModal();
  return new Promise(resolve=>d.onclose=()=>resolve(d.returnValue==='yes'));
}
document.querySelectorAll('[data-icon]').forEach(e=>e.replaceChildren(icon(e.dataset.icon).firstChild));
document.querySelectorAll('.brand').forEach(e=>e.append(box('mark',icon('wave')),'Seamless'));
$('supported').append(...services.map(logo));
let key='', statusData=null, page='', current=0, offset=0, mark=null, before=[null], serial=0;
let pendingPoll=false, watching=false;
const configured = s=>s==='file'||statusData?.services.some(x=>x.service===s&&x.configured);
async function request(path,body,type) {
  const r=await fetch(path,{method:'POST',headers:{Authorization:'Bearer '+key,'Content-Type':type},body});
  const data=await r.json().catch(()=>null);
  if(!r.ok)throw Error(data?.error || (r.status===413?'Tệp quá lớn. Mỗi tệp CSV tối đa 16 MiB.':'Không thể xử lý yêu cầu. Kiểm tra lại dữ liệu.'));
  return data;
}
const api=(op,fields={})=>request('/api',JSON.stringify({op,...fields}),'application/json');
function updateStatus(v) {
  statusData=v;
  $('badge').textContent=v.review>99?'99+':v.review;
  $('badge').hidden=!v.review;
  const group=box('logos');
  for(const s of services) {
    const image=logo(s);
    image.classList.toggle('off',!configured(s));
    group.append(image);
  }
  $('side-status').replaceChildren(group,el('small',services.filter(configured).length+' / 4 dịch vụ đã cấu hình'));
}
async function refresh() {
  const version=++serial;
  const work=page==='inbox'?api('inbox',{offset}):page==='review'?api('job',{id:current,offset}):page==='schedules'?api('schedules'):null;
  const [v,detail]=await Promise.all([api('status',{before:page==='jobs'?before.at(-1):null}),work]);
  if(version!==serial)return;
  updateStatus(v);
  if(page==='inbox')renderInbox(detail);
  if(page==='jobs')renderJobs(v);
  if(page==='review'){
    watching=!!(detail.active||detail.batch?.active);
    renderReview(detail);
  }
  if(page==='schedules')renderSchedules(detail);
  if(page==='accounts')renderAccounts();
}
async function go(next,id=0) {
  if(next==='review'||next==='inbox') { current=id; offset=0; }
  if(next==='jobs' && page!=='review') before=[null];
  page=next;
  ++serial;
  for(const panel of document.querySelectorAll('.content>section'))panel.hidden=panel.id!==next;
  for(const b of document.querySelectorAll('[data-page]')) {
    if(b.dataset.page===(['review','inbox'].includes(next)?'jobs':next))b.setAttribute('aria-current','page');
    else b.removeAttribute('aria-current');
  }
  window.scrollTo(0,0);
  if(next==='review')$('job').replaceChildren(el('p','Đang mở…'));
  if(next!=='transfer' && next!=='play') await refresh();
}
for(const b of document.querySelectorAll('[data-page]'))b.onclick=action(()=>go(b.dataset.page));
$('manage').onclick=action(()=>go('accounts'));
$('back').onclick=action(()=>go('jobs'));
$('refresh').onclick=action(refresh);
$('logout').onclick=()=>{key='';$('key').value=''; location.reload();};
$('reveal').onclick=()=>{
  const hidden=$('key').type==='password';
  $('key').type=hidden?'text':'password';
  $('reveal').setAttribute('aria-label',hidden?'Ẩn khóa':'Hiện khóa');
};
$('sign').onsubmit=action(async()=>{
  key=$('key').value.trim();
  $('login-error').textContent='';
  try {
    const [v,bookmark]=await Promise.all([api('status'),api('load')]);
    updateStatus(v);
    showMarker(bookmark);
  } catch(e) { $('login-error').textContent=e.message; key=''; return; }
  $('key').value='';
  $('login').hidden=true;
  $('desk').hidden=false;
  source=services.find(configured)||'file';
  target=services.find(s=>s!==source && configured(s)) || 'file';
  await go('transfer');
  resetTransfer();
});
function renderAccounts() {
  const info={
    spotify:'SPOTIFY_CLIENT_ID hoặc SPOTIFY_TOKEN',
    apple:'APPLE_DEVELOPER_TOKEN và APPLE_USER_TOKEN',
    tidal:'TIDAL_CLIENT_ID hoặc TIDAL_TOKEN',
    youtube:'GOOGLE_CLIENT_ID và GOOGLE_CLIENT_SECRET hoặc GOOGLE_TOKEN'
  };
  const list=box('box');
  for(const s of services) {
    const x=statusData.services.find(a=>a.service===s);
    const row=box('line',logo(s),copy(names[s],x.configured?'Đã cấu hình':x.connectable?'Sẵn sàng đăng nhập':'Cần thiết lập trên máy chủ'));
    if(x.connectable)row.append(btn(x.configured?'Kết nối lại':'Đăng nhập',async()=>{
      const v=await api('connect',{service:s});
      const a=link('Tiếp tục đến '+names[s],v.url);
      row.querySelector('a')?.remove();
      row.append(a);
      a.focus();
      say('Sau khi đăng nhập, quay lại đây và chọn Kiểm tra lại.');
    },'secondary','link'));
    if(!x.connectable && !x.configured)row.append(el('small',info[s]));
    list.append(row);
  }
  list.append(box('line',logo('file'),copy('Tệp CSV','Sẵn sàng nhập và sao lưu'),btn('Nhập CSV',()=>{
    source='file'; kind='playlist'; resetTransfer(); return go('transfer');
  },'secondary')));
  $('services').replaceChildren(list,el('p','Để dùng OAuth, đặt PUBLIC_URL và đăng ký đường dẫn /oauth/callback. Apple Music dùng hai token MusicKit trên máy chủ. Trạng thái cấu hình chưa xác minh quyền tài khoản.','note'));
}
$('check-accounts').onclick=action(async()=>{await refresh();resetTransfer();say('Đã cập nhật trạng thái dịch vụ.');});

let source='file', target='file', kind='all', likes=true, existing=false, destId='';
let selected=new Map(), customName='', sourceVersion=0, targetVersion=0;
const same=(s,t)=>s===t && s!=='file';
const permitted=(s,side)=>s!=='file' || ['all','playlist'].includes(kind) || (side==='target' && kind==='likes');
const defaultOther=(s,side)=>Object.keys(names).find(x=>!same(x,s)&&permitted(x,side)&&configured(x))||services.find(x=>x!==s);
const routeName=r=>r.name || (r.kind==='playlist'?r.from_id:kinds[r.kind]);
const path=r=>names[r.source]+' → '+names[r.target];
const about=j=>'#'+j.id+' · '+path(j.route);
function parseId(raw,s,playlist=false) {
  const value=raw.trim();
  if(/^[\w.-]{1,160}$/.test(value) && !['.','..'].includes(value))return value;
  if(s==='spotify' && value.startsWith('spotify:'+(playlist?'playlist':'track')+':'))return parseId(value.split(':')[2],s);
  try {
    const u=new URL(value);
    const parts=u.pathname.split('/').filter(Boolean);
    const allowed={
      spotify:['open.spotify.com'],apple:['music.apple.com'],tidal:['tidal.com','listen.tidal.com','www.tidal.com'],
      youtube:['music.youtube.com','www.youtube.com','youtube.com','youtu.be','m.youtube.com']
    };
    if(u.protocol!=='https:' || !allowed[s]?.includes(u.hostname))throw Error();
    let id=parts.at(-1);
    if(s==='youtube') id=playlist?u.searchParams.get('list'):u.searchParams.get('v')||(u.hostname==='youtu.be'?id:'');
    else if(playlist && !parts.includes('playlist'))throw Error();
    else if(!playlist && s==='apple')id=u.searchParams.get('i') || (parts.includes('song')?id:'');
    else if(!playlist && !parts.includes('track'))throw Error();
    if(id && /^[\w.-]{1,160}$/.test(id))return id;
  } catch { /* common validation below */ }
  throw Error('Dán liên kết hoặc ID '+(playlist?'playlist':'bài hát')+' của '+names[s]+'.');
}
function selectors() {
  for(const b of $('kinds').children)b.setAttribute('aria-pressed',String(kind===b.dataset.kind));
  for(const side of ['source','target']) {
    $(side).replaceChildren();
    for(const [s,title] of Object.entries(names)) {
      const b=btn(s==='apple'?'Apple':s==='file'?'CSV':title,()=>{
        if(side==='source') {
          if(s===source)return;
          source=s;
          if(same(source,target))target=defaultOther(source,'target');
          resetTransfer();
        } else {
          if(s===target)return;
          target=s;
          destId='';existing=false;customName='';
          selectors();renderTarget();updateSummary();
        }
      });
      b.title=title;
      b.setAttribute('aria-label',title);
      b.setAttribute('aria-pressed',String((side==='source'?source:target)===s));
      b.prepend(logo(s));
      b.disabled=!permitted(s,side)||(side==='target' && same(s,source));
      $(side).append(b);
    }
  }
  $('swap').disabled=source===target || !permitted(target,'source');
}
function resetTransfer() {
  if(!permitted(source,'source'))source=services.find(configured)||'spotify';
  if(!permitted(target,'target')||same(source,target))target=defaultOther(source,'target');
  selected=new Map();
  likes=true; existing=false; destId=''; customName='';
  selectors();renderSource();renderTarget();updateSummary();
}
for(const b of $('kinds').children)b.onclick=()=>{if(kind!==b.dataset.kind){kind=b.dataset.kind;resetTransfer();}};
$('swap').onclick=()=>{[source,target]=[target,source];resetTransfer();};
function updateSummary() {
  const amount=kind==='all'?'Tất cả playlist'+(likes&&source!=='file'?' và bài yêu thích':''):
    kind==='playlist'?total(selected.size)+' playlist':kinds[kind];
  $('summary').textContent=amount+' · '+names[source]+' → '+names[target];
  const ready=configured(source)&&configured(target)&&(kind!=='playlist'||selected.size>0)&&(!existing||!!destId);
  $('summary-detail').textContent=!configured(source)||!configured(target)?'Kết nối hai dịch vụ để bắt đầu.':
    target==='file'?'Lưu bản sao trên máy chủ để tải xuống.':kind==='artists'?'Bạn sẽ kiểm tra từng nghệ sĩ trước khi ghi.':
    'Chạy nền. Bạn có thể đóng trang sau khi bắt đầu.';
  $('start').disabled=!ready;
  $('start').replaceChildren(kind==='all'?'Nhập tất cả':target==='file'?'Sao lưu':kind==='artists'?'Xem trước':'Chuyển ngay',icon('right'));
  $('preview').hidden=['all','artists'].includes(kind)||target==='file';
  $('preview').disabled=!ready;
}
function needService(s) {
  return box('note',el('strong','Kết nối '+names[s]),el('small','Cần quyền đọc hoặc ghi thư viện của bạn.'),
    btn('Mở kết nối',()=>go('accounts'),'secondary','link'));
}
function option(type,name,label,detail,checked,onchange) {
  const i=el('input');
  i.type=type;i.name=name;i.checked=checked;i.onchange=()=>onchange(i.checked);
  const l=el('label','','choice');
  l.append(i,copy(label,detail));
  return l;
}
function utcDate(seconds) {
  return new Date(seconds*1000).toLocaleString('vi-VN',{hour:'2-digit',minute:'2-digit',day:'numeric',month:'numeric'});
}
function csvField(value) {
  let s=String(value??'');
  if(/^\s*[=+@-]|^[\t\r\n]/.test(s))s="'"+s;
  return '"'+s.replaceAll('"','""')+'"';
}
const csvHeader='Title,Artist,Duration MS,ISRC,Spotify URI\r\n';
function saveCsv(name,parts) {
  const url=URL.createObjectURL(new Blob(['\ufeff',csvHeader,...parts],{type:'text/csv;charset=utf-8'}));
  const a=el('a');
  a.href=url;a.download=name.replace(/[\\/:*?"<>|]/g,'-')+'.csv';
  document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),30000);
}
async function exportJob(j) {
  const parts=[];
  let after=0;
  do {
    const v=await api('export',{id:j.id,after});
    parts.push(v.items.map(t=>{
      const id=j.route.source==='spotify'?t.id:j.route.source==='file'&&t.id.startsWith('spotify.')?t.id.slice(8):'';
      return [t.title,t.artist,t.duration_ms,t.isrc,id?'spotify:track:'+id:''].map(csvField).join(',')+'\r\n';
    }).join(''));
    after=v.next;
  } while(after);
  saveCsv(routeName(j.route),parts);
}
function dropzone() {
  const label=el('label','','drop'), field=el('input');
  field.type='file';field.multiple=true;field.accept='.csv,text/csv';
  label.append(icon('upload'),el('strong','Chọn hoặc thả các tệp CSV'),el('small','Mỗi tệp là một playlist · Tối đa 16 MiB/tệp'),field);
  label.ondragover=e=>{e.preventDefault();label.classList.add('drag');};
  label.ondragleave=()=>label.classList.remove('drag');
  label.ondrop=action(e=>upload(e.dataTransfer.files));
  field.onchange=action(()=>upload(field.files));
  const version=sourceVersion;
  async function upload(files) {
    if(!files.length || field.disabled)return;
    const list=Array.from(files);
    field.disabled=true;
    let count=0;
    try {
      for(const file of list) {
        if(sourceVersion!==version)break;
        const name=file.name.replace(/\.csv$/i,'');
        label.querySelector('strong').textContent='Đang nhập '+(count+1)+' / '+list.length;
        const v=await request('/import?name='+encodeURIComponent(name),file,'text/csv');
        if(sourceVersion===version)selected.set(v.id,v);
        count++;
      }
      say('Đã nhập '+count+' playlist.');
    } finally {
      if(sourceVersion===version){renderSource();renderTarget();updateSummary();}
    }
  }
  return box('library',label,btn('Tải CSV mẫu',()=>saveCsv('Seamless-mau',['Qua ô cửa,Minh An,181000,,\r\nChuyến tàu đêm,An Hà,201000,,\r\n']),'bare','download'));
}
function renderSource() {
  const container=$('source-body'), version=++sourceVersion;
  container.replaceChildren();
  if(!configured(source)){container.append(needService(source));return;}
  if(source==='file')container.append(dropzone());
  if(kind==='all') {
    container.append(box('note',el('strong',source==='file'?'Tất cả tệp đã nhập':'Tất cả playlist'),
      el('small',source==='file'?'Bao gồm các tệp đã lưu trước đó. Chọn mục Playlist để chỉ chuyển một số tệp.':
      'Máy chủ đọc từng trang và đưa các playlist có quyền truy cập vào hàng đợi.')));
    if(source!=='file')container.append(option('checkbox','likes','Bài yêu thích',source==='youtube'?'Bao gồm video bạn đã thích trên YouTube.':'Chuyển cả các bài bạn đã đánh dấu yêu thích.',likes,v=>{likes=v;renderTarget();updateSummary();}));
  } else if(kind==='playlist') {
    if(source!=='file') {
      const field=input('Playlist nguồn','Dán liên kết hoặc ID playlist');
      const add=btn('Thêm',()=>{
        const id=parseId(field.value,source,true);
        if(!selected.has(id))selected.set(id,{id,name:'Playlist '+id});
        field.value='';
        renderSource();renderTarget();updateSummary();
      },'secondary');
      field.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();add.click();}};
      container.append(box('paired',field,add));
    }
    container.append(picker('source',source,version));
  } else {
    container.append(el('p',kind==='artists'?'Các nghệ sĩ bạn theo dõi. YouTube dùng danh sách kênh đăng ký.':
      source==='youtube'?'Lấy danh sách video đã thích trên YouTube.':'Lấy tất cả bài đã đánh dấu yêu thích.','note'));
  }
}
function renderTarget() {
  const container=$('target-body'),version=++targetVersion;
  container.replaceChildren();
  if(!configured(target)){container.append(needService(target));return;}
  if(target==='file') {
    container.append(box('note',el('strong','Sao lưu danh sách bài hát'),el('small','Tải từng tệp CSV trong Hoạt động. Tệp lưu tên bài, nghệ sĩ, thời lượng và mã bản thu nếu có.')));
    return;
  }
  if(kind==='all') {
    container.append(box('note',el('strong','Mỗi playlist một bản sao mới'),el('small','Giữ tên, thứ tự và bài lặp. Playlist cũ được giữ nguyên.')));
    if(likes && source!=='file')container.append(box('note',el('strong',target==='youtube'?'Thích video tương ứng':'Thêm vào Bài yêu thích'),el('small','Chỉ thêm các bài còn thiếu.')));
  } else if(kind==='playlist') {
    const change=value=>{existing=value;destId='';renderTarget(); updateSummary();};
    container.append(option('radio','mode','Tạo playlist mới','Dùng tên từ playlist nguồn.',!existing,()=>change(false)));
    if(!existing && selected.size===1) {
      const field=input('Tên playlist đích','Tên playlist đích',customName||[...selected.values()][0].name);
      field.maxLength=100;
      field.oninput=()=>{customName=field.value.trim();};
      container.append(field);
    }
    if(selected.size<=1)container.append(option('radio','mode','Dùng playlist có sẵn','Chỉ thêm nếu các bài đầu tiên đúng thứ tự.',existing,()=>change(true)));
    if(existing) {
      const field=input('Playlist đích','Liên kết hoặc ID playlist đích',destId);
      field.id='to-id';
      field.oninput=()=>{destId=field.value.trim();updateSummary();};
      container.append(field,picker('target',target,version));
    }
  } else {
    container.append(el('p',kind==='artists'?'Theo dõi các nghệ sĩ hoặc đăng ký kênh YouTube đã chọn.':
      target==='youtube'?'Đánh dấu thích các video tương ứng.':'Thêm bài mới vào danh sách yêu thích và giữ các bài đã có.','note'));
  }
  if(target==='tidal' && ['all','playlist'].includes(kind) && !existing)container.append(el('small','TIDAL tạo playlist không công khai. Người có liên kết có thể mở playlist.'));
  if(kind!=='artists')container.append(el('small',kind==='all'?'Bài đã ghép được chuyển ngay. Những bài bạn ghép sau sẽ được thêm vào cuối playlist.':'Nếu chưa chắc chắn về bản thu, Seamless sẽ để riêng playlist đó cho bạn duyệt.' ));
}
function picker(side,s,version) {
  const root=box('library'),data=new Map(side==='source'?selected:[]);
  const field=input('Lọc playlist','Tìm trong playlist đã tải…');
  field.type='search';
  const bar=box('between'),list=box('options');
  const more=btn('Tải thêm',()=>load(),'secondary');
  root.append(field,bar,list,more);
  let cursor=null, loading=false;
  const fresh=()=>version===(side==='source'?sourceVersion:targetVersion);
  const fold=v=>String(v).toLowerCase().normalize('NFD').replace(/\p{M}/gu,'').replaceAll('đ','d');
  function changed() {
    if(selected.size>1){existing=false;destId='';}
    customName='';
    renderTarget();updateSummary();
  }
  function draw() {
    const visible=Array.from(data.values()).filter(x=>fold(x.name).includes(fold(field.value)));
    bar.replaceChildren(el('strong',side==='source'?total(selected.size)+' đã chọn':'Chọn playlist đích'));
    if(side==='source'&&visible.length) {
      const all=visible.every(x=>selected.has(x.id));
      bar.append(btn(all?'Bỏ chọn':'Chọn cả trang',()=>{
        for(const p of visible)if(all)selected.delete(p.id);else selected.set(p.id,p);
        changed();draw();
      },'bare'));
    }
    list.replaceChildren();
    if(!visible.length)list.append(el('small',loading?'Đang tải…':data.size?'Không có kết quả.':'Chưa có playlist.'));
    for(const p of visible) {
      const item=el('label','','pick');
      const check=el('input');
      check.type=side==='source'?'checkbox':'radio';check.name=side+'-selection';
      check.checked=side==='source'?selected.has(p.id):destId===p.id;
      check.onchange=()=>{
        if(side==='source') {
          if(check.checked)selected.set(p.id,p);else selected.delete(p.id);
          const y=list.scrollTop;
          changed();draw();list.scrollTop=y;
        } else {
          destId=p.id;$('to-id').value=destId;updateSummary();
        }
      };
      item.append(art(p.id),copy(p.name||p.id,p.total==null?p.id:total(p.total)+' bài'),check);
      list.append(item);
    }
  }
  async function load() {
    if(loading||!fresh())return;
    loading=true;more.disabled=true;more.textContent='Đang tải…';draw();
    try {
      const v=await api('playlists',{service:s,cursor});
      root.querySelector('.warn')?.remove();
      if(!fresh())return;
      for(const p of v.items)data.set(p.id,p);
      cursor=v.next;
      more.hidden=!cursor;
      more.textContent='Tải thêm';
    } catch(e) {
      if(!fresh())return;
      more.textContent='Tải lại danh sách';
      root.querySelector('.warn')?.remove();
      root.append(el('small',e.message,'note warn'));
    } finally {loading=false;more.disabled=false;draw();}
  }
  field.oninput=draw;
  load();
  return root;
}
async function submit(preview) {
  if($('start').disabled)return;
  if(kind==='all') {
    const result=await api('import_all',{source,target,likes:source!=='file' && likes});
    if(result.existing)say('Đã mở lần nhập đang xử lý.');
    before=[null];
    return go('review',result.id);
  }
  const routes=(kind==='playlist'?Array.from(selected.values()):[null]).map(p=>({
    source,target,kind,from_id:p?.id||'',to_id:existing?parseId(destId,target,true):'',
    name:p?(selected.size===1&&customName?customName:p.name||p.id).slice(0,100):kinds[kind]
  }));
  const ids=[];
  for(let n=0;n<routes.length;n+=100) {
    const v=await api('preview',{routes:routes.slice(n,n+100),auto:!preview && kind!=='artists'});
    ids.push(...v.ids);
  }
  before=[null];
  if(ids.length===1)return go('review',ids[0]);
  await go('jobs');
}
$('preview').onclick=action(()=>submit(true));
$('route').onsubmit=action(e=>{if(e.submitter===$('start'))return submit(false);});

function batchPhase(j) {
  if(!j.batch||j.stage==='cancelled'||j.stage==='scan')return j.stage;
  if(j.batch.active)return 'running';
  if(j.batch.pending)return 'review';
  if(j.batch.cancelled)return 'cancelled';
  return 'done';
}
Object.assign(phases,{scan:'Tìm playlist',listed:'Đã đọc thư viện',running:'Đang nhập',empty:'Không có bài'});
runnable.push('scan');
function tag(j) {
  const phase=batchPhase(j), paused=!j.active && runnable.includes(phase);
  const busy=j.active || j.batch?.active;
  let label=paused?'Đã tạm dừng':phases[phase]||phase;
  if(j.active && j.due>Date.now()/1000)label='Chờ đến '+utcDate(j.due);
  const cls=phase==='done'?'good':busy?'busy':['empty','cancelled'].includes(phase)?'':'warn';
  return el('span',label,'tag '+cls);
}
function jobLine(j) {
  let detail=about(j);
  if(j.batch)detail+=' · '+j.batch.done+'/'+j.batch.total+' hoàn tất';
  else if(j.total)detail+=' · '+total(j.total)+' mục';
  if(j.stage==='review'&&j.missing)detail+=' · '+total(j.missing)+' cần ghép';
  const open=btn('',()=>go('review',j.id),'job-link');
  open.append(art(j.id),copy(routeName(j.route),detail));
  const row=box('line',open,tag(j));
  if(j.message)row.append(el('small',j.message,'wide'));
  return row;
}
function renderJobs(v) {
  $('activity-stats').textContent=total(v.active)+' tác vụ trong hàng đợi · '+total(v.review)+' cần duyệt';
  const list=box('box');
  const eligible=v.jobs.filter(j=>j.stage==='review'&&!j.missing&&j.total>j.skipped);
  const controls=box('actions');
  if(v.review)controls.append(btn('Bài cần ghép',()=>go('inbox'),'secondary'));
  if(eligible.length>1)controls.append(btn('Duyệt '+eligible.length+' bản sẵn sàng',async()=>{
    if(await ask('Chuyển các bản đã ghép?',eligible.map(j=>copy(routeName(j.route),path(j.route))),'Chuyển ngay')){
      await api('approve',{ids:eligible.map(j=>j.id)});await refresh();
    }
  },'primary'));
  for(const j of v.jobs)list.append(jobLine(j));
  $('jobs-list').replaceChildren();
  if(controls.children.length)$('jobs-list').append(controls);
  $('jobs-list').append(v.jobs.length?list:empty('layers','Chưa có lần chuyển nào','Khi bắt đầu nhập, bạn có thể theo dõi tiến độ ở đây.'));
  $('pages').replaceChildren();
  if(before.length>1)$('pages').append(btn('Mới hơn',()=>{before.pop();return refresh();},'secondary','left'));
  if(v.next)$('pages').append(btn('Cũ hơn',()=>{before.push(v.next);return refresh();},'secondary','right'));
}
function pager(parent,length,more) {
  if(!offset&&!more)return;
  const move=async delta=>{offset=Math.max(0,offset+delta); await refresh();window.scrollTo(0,0);};
  const prev=btn('Trước',()=>move(-30),'secondary','left');
  const next=btn('Sau',()=>move(30),'secondary','right');
  prev.disabled=offset===0;next.disabled=!more;
  parent.append(box('actions',prev,el('small',length?(offset+1)+' – '+(offset+length):'Hết danh sách'),next));
}
function progress(done,n) {
  const p=el('progress');
  p.max=Math.max(n,1);p.value=Math.min(n,done);
  p.setAttribute('aria-label','Tiến độ');
  return p;
}
function controlsFor(j,active,resumable) {
  const actions=box('actions');
  async function change(op) {
    await api(op,{id:j.id});await refresh();
  }
  if(active)actions.append(btn('Tạm dừng',()=>change('pause'),'secondary'));
  else if(resumable)actions.append(btn('Tiếp tục',()=>change('resume'),'primary','right'));
  if(!['done','cancelled','empty'].includes(batchPhase(j)))actions.append(btn('Dừng hẳn',async()=>{
    if(await ask('Dừng lần nhập này?',[el('p','Các bài đã chuyển sẽ được giữ lại. Mọi bước còn lại của lần nhập sẽ bị hủy.')],'Dừng hẳn'))await change('cancel');
  },'bare danger'));
  return actions;
}
function renderBatch(j,summary) {
  const b=j.batch;
  const controls=controlsFor(j,j.active||b.active,j.stage==='scan'||b.pending>0);
  summary.append(progress(b.done,b.total),el('strong',b.done+' / '+b.total+' bộ sưu tập hoàn tất'),
    el('small',b.active+' đang xử lý · '+b.pending+' cần kiểm tra · '+b.cancelled+' đã dừng'));
  if(j.stage==='scan'&&j.active)summary.append(el('p','Đang tìm playlist trên các trang tiếp theo.'));
  if(!b.total && j.stage==='listed')summary.append(el('p','Thư viện nguồn chưa có playlist. Hãy nhập tệp hoặc chọn dịch vụ khác.'));
  if(b.pending)controls.prepend(btn('Bài cần ghép',()=>go('inbox'),'secondary'));
  if(controls.children.length)summary.append(controls);
  if(j.jobs.length) {
    const list=box('box',...j.jobs.map(jobLine));
    $('job').append(list);
    pager($('job'),j.jobs.length,offset+j.jobs.length<b.total);
  }
}
function whenOptions(initial=24) {
  const select=el('select');
  select.setAttribute('aria-label','Chu kỳ đồng bộ');
  for(const [n,t] of [[1,'Mỗi giờ'],[6,'Mỗi 6 giờ'],[24,'Mỗi ngày'],[168,'Mỗi tuần']])select.add(new Option(t,n));
  select.value=initial;
  return select;
}
function renderReview(j) {
  const parent=$('job'),r=j.route;
  const summary=box('box',box('between',el('h1',routeName(r)),tag(j)),el('p',about(j)));
  parent.replaceChildren(summary);
  $('back').replaceChildren(icon('left'),j.batch_id?'Lần nhập #'+j.batch_id:'Hoạt động');
  $('back').onclick=action(()=>j.batch_id?go('review',j.batch_id):go('jobs'));
  if(j.message)summary.append(el('p',j.message,'note warn'));
  if(j.batch)return renderBatch(j,summary);
  const file=r.target==='file',ready=j.total-j.missing-j.skipped;
  const n=j.stage==='match'?j.scanned:j.stage==='read'?0:
    ['verify','check','recheck','apply'].includes(j.stage)?j.remote:ready;
  if(j.total)summary.append(progress(n,j.total));
  summary.append(el('strong',file?total(j.total)+' bài đã đọc':total(j.total)+' mục · '+total(ready)+' đã ghép · '+total(j.skipped)+' bỏ qua'));
  if(!file)summary.append(el('small',j.stage==='match'?'Đã kiểm tra '+total(j.scanned)+' mục':
    (j.stage==='read'?'Đang đọc nguồn':total(j.missing)+' cần ghép · '+total(j.remote)+' mục đích đã đọc')));
  if(j.due>Date.now()/1000)summary.append(el('small','Tự thử lại lúc '+utcDate(j.due)));
  const actions=controlsFor(j,j.active,runnable.includes(j.stage));
  async function mutate(op,fields={}) {
    await api(op,{id:j.id,...fields});offset=0;await refresh();
  }
  if(j.deferred)summary.append(el('p','Các bài đã ghép trước được giữ nguyên. Những bài bạn ghép sau sẽ được thêm vào cuối.','note'));
  if(j.stage==='review') {
    if(j.missing && !j.scheduled)actions.prepend(btn('Bỏ qua '+j.missing+' mục',async()=>{
      if(await ask('Bỏ qua các bài chưa ghép?',[el('p','Các bài vẫn còn trong bản sao CSV. Bạn có thể hoàn tác trước khi ghi.')],'Bỏ qua'))await mutate('skip');
    },'secondary'));
    if(j.skipped)actions.prepend(btn('Hoàn tác bỏ qua',()=>mutate('skip',{undo:true}),'secondary'));
  }
  if(j.stage==='conflict')summary.append(el('p','Thứ tự bài đã thay đổi hoặc playlist bị rút ngắn. Seamless đã dừng để bảo vệ các chỉnh sửa của bạn.','note warn'));
  if(j.stage==='uncertain')summary.append(el('p','Dịch vụ chưa xác nhận đủ bài. Hãy kiểm tra thư viện trước khi chạy lại.','note warn'));
  if(j.stage==='new_unknown')summary.append(el('p','Chưa xác nhận được việc tạo playlist. Kiểm tra dịch vụ đích, tạo thủ công nếu cần rồi gắn liên kết bên dưới.','note warn'));
  if(['conflict','new_unknown'].includes(j.stage)&&!j.scheduled&&r.kind==='playlist') {
    actions.prepend(btn('Gắn playlist đích',async()=>{
      const field=input('Playlist đích','Liên kết hoặc ID playlist');
      if(await ask('Dùng playlist đã có',[field],'Gắn playlist'))await mutate('attach',{to_id:parseId(field.value,r.target,true)});
    },'secondary'));
  }
  if(['review','conflict','uncertain'].includes(j.stage)&&ready>0&&!j.missing) {
    actions.prepend(btn(j.stage==='review'?'Xác nhận chuyển':'Kiểm tra và tiếp tục',()=>mutate('apply'),'primary','tick'));
  }
  if(!['read','cancelled'].includes(j.stage)&&r.kind!=='artists'&&j.total)
    actions.append(btn('Tải CSV',()=>exportJob(j),'secondary','download'));
  if(actions.children.length)summary.append(actions);
  if(j.stage==='done'&&!file&&r.source!=='file'&&r.kind==='playlist'&&!j.skipped&&!j.deferred&&j.total) {
    const interval=whenOptions();
    parent.append(box('box',el('h2','Đồng bộ bài mới'),el('p','Chỉ thêm bài ở cuối playlist. Thay đổi thứ tự hoặc xóa bài sẽ cần bạn kiểm tra.'),
      box('actions',interval,btn('Lưu lịch',async()=>{
        await api('schedule',{id:j.id,hours:Number(interval.value)});await go('schedules');
      },'primary','sync'))));
  }
  if(j.rows.length) {
    const list=box('box',el('h2',j.stage==='review'?'Kiểm tra bản ghép':'Danh sách'));
    for(const x of j.rows)list.append(trackRow(j,x,false));
    parent.append(list);
    pager(parent,j.rows.length,offset+30<j.total);
  }
}
function search(s,q) {
  const x=encodeURIComponent(q);
  return {spotify:'https://open.spotify.com/search/'+x,apple:'https://music.apple.com/search?term='+x,
    tidal:'https://tidal.com/search?q='+x,youtube:'https://music.youtube.com/search?q='+x}[s];
}
function openURL(s,id,seconds=0) {
  const x=encodeURIComponent(id);
  return {spotify:'https://open.spotify.com/track/'+x,apple:'https://music.apple.com/song/'+x,
    tidal:'https://tidal.com/browse/track/'+x,youtube:'https://music.youtube.com/watch?v='+x+'&t='+seconds}[s];
}
function detailOf(t) {
  return [t.artist,t.duration_ms?duration(Math.round(t.duration_ms/1000)):'',t.isrc].filter(Boolean).join(' · ');
}
function trackRow(j,x,inbox) {
  const r=j.route,t=x.item, line=box('line');
  const name=t.title||t.id||'Thiếu thông tin';
  const track=box('track',el('span',x.seq,'num'),copy(name,detailOf(t)));
  if(r.target!=='file' && !['read','match'].includes(j.stage)) {
    if(x.dest && r.kind!=='artists')track.append(link('Mở bài',openURL(r.target,x.dest)));
    else track.append(el('span',x.dest?'Đã ghép':x.dest===''?'Bỏ qua':'Cần ghép',x.dest?'tag good':'tag warn'));
  }
  line.append(track);
  if(j.stage==='review'&&(!x.dest||!j.deferred)) {
    const actions=box('actions');
    if(inbox)actions.append(btn(routeName(r)+' · '+names[r.target],()=>go('review',j.id),'bare'));
    actions.append(btn(x.dest?'Sửa bản ghép':x.suggestions.length?'Xem '+x.suggestions.length+' gợi ý':'Ghép thủ công',()=>choose(j,x),'secondary'));
    if(!inbox && !j.scheduled && !x.dest)actions.append(btn(x.dest===''?'Hoàn tác':'Bỏ qua',async()=>{
      await api('skip',{id:j.id,seq:x.seq,undo:x.dest===''});offset=0;await refresh();
    },'bare'));
    line.append(actions);
  }
  return line;
}
async function choose(j,x) {
  const s=j.route.target,t=x.item;
  const children=[copy(t.title,detailOf(t)),link('Tìm trên '+names[s],search(s,t.title+' '+t.artist))];
  const manual=input('ID đích','Dán liên kết hoặc ID đích',x.dest||'');
  for(const hit of x.suggestions) {
    const label=el('label','','pick');
    const radio=el('input');radio.type='radio';radio.name='match';
    radio.onchange=()=>{manual.value=hit.id;};
    label.append(radio,copy(hit.title,detailOf(hit)),link('Mở',openURL(s,hit.id)));
    children.push(label);
  }
  manual.oninput=()=>{for(const i of $('dialog-body').querySelectorAll('input[type=radio]'))i.checked=false;};
  children.push(manual);
  if(j.automatic)children.push(el('small','Lựa chọn này cũng áp dụng cho cùng bản thu đang chờ trong lần nhập này. Khi ghép đủ bài, việc chuyển sẽ tiếp tục.'));
  if(!await ask('Ghép với '+names[s],children,'Dùng bản này'))return;
  const dest=j.route.kind==='artists'?manual.value.trim():parseId(manual.value,s);
  await api('map',{id:j.id,seq:x.seq,dest});
  offset=0;await refresh();
}
function renderInbox(v) {
  const list=$('inbox-list');
  list.replaceChildren(v.items.length?box('box',...v.items.map(x=>trackRow({...x,stage:'review'},x,true))):
    empty('tick','Đã duyệt hết bài','Bạn có thể kiểm tra tiến độ và lỗi kết nối trong Hoạt động.','Xem hoạt động','jobs'));
  pager(list,v.items.length,v.more);
}
$('inbox-back').onclick=action(()=>go('jobs'));

function renderSchedules(list) {

  const root=$('schedule-list');
  root.replaceChildren();
  if(!list.length)root.append(empty('sync','Chưa có lịch đồng bộ','Mở một playlist đã chuyển hoàn tất và chọn Lưu lịch.'));
  for(const s of list) {
    const interval=whenOptions(s.hours);
    const busy=s.job&&!['done','cancelled'].includes(s.stage);
    const row=box('box',box('between',el('h2',routeName(s.route)),el('span',s.enabled?'Đã bật':'Đang tắt',s.enabled?'tag good':'tag')),
      el('p',path(s.route)+(s.enabled?' · Lần tới '+utcDate(s.due):'')));
    const controls=box('actions');
    const toggle=btn(s.enabled?'Tắt lịch':'Bật lịch',async()=>{
      if(s.enabled&&busy&&!await ask('Tắt lịch đang chạy?',[el('p','Dừng lần đồng bộ này và giữ những bài đã chuyển.')],'Tắt lịch'))return;
      await api('enable',{id:s.id,enabled:!s.enabled});await refresh();
    },'secondary');
    if(s.enabled) {
      controls.append(interval,btn('Lưu',async()=>{await api('schedule',{id:s.anchor,hours:Number(interval.value)});await refresh();say('Đã lưu lịch.');},'secondary'));
      if(!busy)controls.append(btn('Đồng bộ ngay',async()=>{
        const v=await api('sync_now',{id:s.id});await go('review',v.id);
      },'primary','sync'));
    }
    controls.append(toggle);
    if(s.job)controls.append(btn('#'+s.job+' · '+phases[s.stage],()=>go('review',s.job),'bare'));
    if(s.message)row.append(el('p',s.message,'note warn'));
    row.append(controls);root.append(row);
  }
}

function showMarker(b) {
  mark=b;
  const dest=$('destinations');
  dest.replaceChildren();
  if(!b) {
    dest.append(empty('play','Mốc nghe của bạn','Dán liên kết, lấy bài từ Spotify hoặc nhập tên bài rồi lưu vị trí.',''));
    return;
  }
  $('title').value=b.title;$('artist').value=b.artist;
  $('time').value=duration(b.seconds);$('isrc').value=b.isrc||'';
  dest.append(el('h2',b.title||'Bản thu'),el('p',b.artist+' · '+duration(b.seconds)));
  for(const s of services) {
    const id=b.links[s];
    const buttons=box('actions',link(id?'Mở bài':'Tìm bản thu',id?openURL(s,id,b.seconds):search(s,b.title+' '+b.artist)));
    if(s==='spotify'&&id&&configured(s))buttons.append(btn('Phát từ '+duration(b.seconds),async()=>{
      await api('play_spotify',{id,seconds:b.seconds});say('Đã gửi đến thiết bị Spotify đang hoạt động.');
    },'secondary'));
    buttons.append(btn(id?'Sửa ID':'Ghép bài',async()=>{
      const field=input('Liên kết hoặc ID','Liên kết hoặc ID bài hát',id||'');
      if(!id&&b.isrc&&configured(s)&&s!=='youtube'){
        try { field.value=(await api('resolve',{target:s,item:{title:b.title,artist:b.artist,isrc:b.isrc,id:''}})).id||''; }
        catch(e) {say(e.message);}
      }
      if(!await ask('Ghép bài trên '+names[s],[field],'Lưu'))return;
      const updated={...b,links:{...b.links,[s]:parseId(field.value,s)}};
      await api('save',{bookmark:updated});showMarker(updated);
    },'bare'));
    dest.append(box('line',logo(s),copy(names[s],s==='youtube'&&id?'Đã gắn mốc vào liên kết':'Mốc nghe '+duration(b.seconds)),buttons));
  }
}
$('marker').onsubmit=action(async()=>{
  const [m,s]=$('time').value.split(':').map(Number);
  const title=$('title').value.trim(),artist=$('artist').value.trim(),isrc=$('isrc').value.trim();
  const same=mark&&mark.title===title&&mark.artist===artist&&(mark.isrc||'')===isrc;
  const b={title,artist,isrc,seconds:m*60+s,links:same?mark.links:{}};
  await api('save',{bookmark:b});showMarker(b);say('Đã lưu mốc nghe.');
});
$('discover').onsubmit=action(async()=>{
  const v=await api('discover',{link:$('share').value.trim()});
  const same=mark&&Object.entries(v.links).some(([s,id])=>mark.links[s]===id);
  showMarker({title:v.title||'',artist:v.artist||'',links:v.links,isrc:same?mark.isrc:'',seconds:same?mark.seconds:0});
  say('Đã tìm thấy '+Object.keys(v.links).length+' dịch vụ. Kiểm tra bản thu và lưu mốc nghe.');
});
$('capture').onclick=action(async()=>{
  const v=await api('playing');
  const b={title:v.title,artist:v.artist,seconds:v.seconds,isrc:v.isrc,links:{...(mark?.links.spotify===v.id?mark.links:{}),spotify:v.id}};
  await api('save',{bookmark:b});showMarker(b);say('Đã lưu mốc nghe trên Spotify.');
});
setInterval(async()=>{
  if(!page||document.hidden||pendingPoll||$('dialog').open||document.activeElement?.matches('input,select'))return;
  if(!['review','jobs','schedules'].includes(page))return;
  if(page==='review'&&!watching)return;
  pendingPoll=true;
  try {await refresh();}
  catch(e) {say(e.message);}
  finally {pendingPoll=false;}
},2000);
