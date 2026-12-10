const names={spotify:'Spotify',apple:'Apple Music',tidal:'TIDAL',youtube:'YouTube Music'};
const phases={read:'Đọc nguồn',match:'Ghép bản thu',review:'Chờ duyệt',check:'Đọc thư viện đích',apply:'Đang ghi',verify:'Kiểm tra kết quả',recheck:'Đối chiếu sau gián đoạn',uncertain:'Cần đối chiếu lại trước khi ghi tiếp',conflict:'Thứ tự đích khác nguồn. Hãy kiểm tra playlist đích.',done:'Đã đối chiếu xong'};
const $=id=>document.getElementById(id);
const text=(tag,value)=>Object.assign(document.createElement(tag),{textContent:value});
let key='',job=0,offset=0,running=false,mark=null,last=null;
const say=s=>{$('notice').textContent=s;};
async function api(op,fields={}){
 const r=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json',Authorization:'Bearer '+key},body:JSON.stringify({op,...fields})});
 const v=await r.json();if(!r.ok)throw Error(v.error||'Yêu cầu chưa hoàn tất.');return v;
}
function action(fn){return async e=>{e?.preventDefault();try{say('');await fn(e);}catch(err){say(err.message);}};}
function button(label,fn){const b=text('button',label);b.type='button';b.onclick=action(fn);return b;}
function link(label,href){const a=text('a',label);a.className='link';a.href=href;a.rel='noreferrer';a.target='_blank';return a;}
function duration(n){return Math.floor(n/60)+':'+String(n%60).padStart(2,'0');}
function openURL(s,id,seconds){const x=encodeURIComponent(id);return {spotify:'https://open.spotify.com/track/'+x,apple:'https://music.apple.com/song/'+x,tidal:'https://tidal.com/browse/track/'+x,youtube:'https://music.youtube.com/watch?v='+x+'&t='+seconds}[s];}
function search(s,q){const x=encodeURIComponent(q);return {spotify:'https://open.spotify.com/search/'+x,apple:'https://music.apple.com/search?term='+x,tidal:'https://tidal.com/search?q='+x,youtube:'https://music.youtube.com/search?q='+x}[s];}
function showMarker(b){
 mark=b;$('destinations').replaceChildren();if(!b)return;
 $('title').value=b.title;$('artist').value=b.artist;$('time').value=duration(b.seconds);$('isrc').value=b.isrc||'';
 $('destinations').append(text('h2','Mở tại mốc '+duration(b.seconds)));
 for(const [s,name] of Object.entries(names)){
  const row=text('div','');row.className='line';const title=text('strong',name),id=b.links[s];
  title.append(text('small',s==='youtube'&&id?'Đã gắn thời gian vào liên kết':'Mốc nghe '+duration(b.seconds)));row.append(title);
  row.append(link(id?'Mở bài':'Tìm bản thu',id?openURL(s,id,b.seconds):search(s,b.title+' '+b.artist)));
  if(s==='spotify'&&id)row.append(button('Phát từ '+duration(b.seconds),async()=>{await api('play_spotify',{id,seconds:b.seconds});say('Spotify đã nhận yêu cầu phát trên thiết bị đang hoạt động.');}));
  row.append(button(id?'Sửa ID':'Ghép ID',async()=>{
   let found=null;if(!id&&b.isrc&&s!=='youtube'){try{found=(await api('resolve',{target:s,item:{title:b.title,artist:b.artist,isrc:b.isrc,id:''}})).id;}catch(err){say(err.message);}}
   const value=prompt('ID bản thu trong dịch vụ '+name,found||id||'');if(!value)return;
   const updated={...b,links:{...b.links,[s]:value.trim()}};await api('save',{bookmark:updated});showMarker(updated);
  }));$('destinations').append(row);
 }
}
$('marker').onsubmit=action(async()=>{const [m,s]=$('time').value.split(':').map(Number);
 const title=$('title').value.trim(),artist=$('artist').value.trim(),isrc=$('isrc').value.trim();
 const same=mark&&mark.title===title&&mark.artist===artist&&mark.isrc===isrc;
 const b={title,artist,isrc,seconds:m*60+s,links:same?mark.links:{}};
 await api('save',{bookmark:b});showMarker(b);say('Đã lưu mốc nghe.');});
$('discover').onsubmit=action(async()=>{const v=await api('discover',{link:$('share').value.trim()});
 const same=mark&&Object.entries(v.links).some(([s,id])=>mark.links[s]===id);
 showMarker({title:v.title||'',artist:v.artist||'',links:v.links,isrc:same?mark.isrc:'',seconds:same?mark.seconds:0});
 say('Đã tìm thấy '+Object.keys(v.links).length+' dịch vụ. Kiểm tra bản thu và lưu mốc nghe.');});
$('capture').onclick=action(async()=>{const v=await api('playing');const b={title:v.title,artist:v.artist,seconds:v.seconds,isrc:v.isrc,links:{...(mark?.links.spotify===v.id?mark.links:{}),spotify:v.id}};
 await api('save',{bookmark:b});showMarker(b);say('Đã lưu bài và vị trí hiện tại trên Spotify.');});
function toggle(sync){$('play').hidden=sync;$('sync').hidden=!sync;$('tabplay').setAttribute('aria-pressed',String(!sync));$('tabsync').setAttribute('aria-pressed',String(sync));}
$('tabplay').onclick=()=>toggle(false);$('tabsync').onclick=()=>toggle(true);
for(const el of [$('source'),$('target')])for(const [s,name]of Object.entries(names))el.add(new Option(name,s));
$('target').value='apple';
function formState(){const p=$('kind').value==='playlist';$('ids').hidden=!p;$('fromid').required=$('toid').required=p;$('channel').hidden=p||![$('source').value,$('target').value].includes('youtube');}
for(const id of ['kind','source','target'])$(id).onchange=formState;
async function refresh(){const v=await api('status');$('services').textContent='Đã cấu hình: '+(v.services.filter(x=>x.configured).map(x=>names[x.service]).join(', ')||'chưa có dịch vụ');$('jobs').replaceChildren();
 $('accounts').replaceChildren();
 for(const service of ['spotify','tidal','youtube'])$('accounts').append(button('Kết nối '+names[service],async()=>{const v=await api('connect',{service});const a=link('Đăng nhập '+names[service],v.url);$('accounts').prepend(a);a.focus();}));
 $('accounts').append(button('Làm mới trạng thái',refresh));
 for(const j of v.jobs){const b=button('#'+j.id+' · '+names[j.route.source]+' → '+names[j.route.target]+' · '+phases[j.stage],async()=>{if(running)return;job=j.id;offset=0;await review();if(last.active)await monitor();});$('jobs').append(b);}
 if(!v.jobs.length)$('jobs').append(text('p','Chưa có lần chuyển nào.'));}
$('sign').onsubmit=action(async()=>{key=$('key').value;await refresh();showMarker(await api('load'));$('key').value='';$('login').hidden=true;$('desk').hidden=false;$('logout').hidden=false;});
$('logout').onclick=()=>location.reload();
$('transfer').onsubmit=action(async()=>{if(running)return;const route={source:$('source').value,target:$('target').value,kind:$('kind').value,from_id:$('fromid').value.trim(),to_id:$('toid').value.trim()};job=(await api('create',{route})).id;offset=0;await refresh();await drive();});
async function review(){
 const j=await api('job',{id:job,offset});last=j;if(j.message)say(j.message);$('review').hidden=false;$('jobname').textContent='#'+job+' · '+phases[j.stage];
 $('counts').textContent=j.total+' mục nguồn · '+j.missing+' mục chưa ghép · '+j.remote+' mục đích đã đọc';
 $('advance').hidden=!['read','match','check','apply','verify','recheck'].includes(j.stage)||running;
 $('apply').hidden=!['review','conflict','uncertain'].includes(j.stage)||j.missing!==0||running;
 $('pause').hidden=!running;$('rows').replaceChildren();
 for(const x of j.rows){
  const row=text('div','');row.className='line';const t=text('strong',x.seq+'. '+(x.item.title||x.item.id||'Mục thiếu thông tin'));t.append(text('small',[x.item.artist,x.item.isrc,x.dest?'ID đích '+x.dest:'Cần duyệt'].filter(Boolean).join(' · ')));row.append(t);
  if(j.stage==='review'){row.append(link('Tìm trên '+names[j.route.target],search(j.route.target,x.item.title+' '+x.item.artist)),button('Ghép ID',async()=>{const dest=prompt('ID đích đã kiểm tra',x.dest||'');if(dest){await api('map',{id:job,seq:x.seq,dest:dest.trim()});await review();}}));}
  $('rows').append(row);
 }
 $('prev').disabled=offset===0||running;$('next').disabled=offset+30>=j.total||running;
}
async function monitor(){
 if(running)return;running=true;
 try{await review();while(last.active){await new Promise(ok=>setTimeout(ok,1100));await review();}}
 finally{running=false;await review();await refresh();}
}
async function drive(){if(running)return;await api('resume',{id:job});await monitor();}
$('advance').onclick=action(drive);$('pause').onclick=action(async()=>{await api('pause',{id:job});say('Đã tạm dừng.');});
$('apply').onclick=action(async()=>{await api('apply',{id:job});await drive();});
$('prev').onclick=action(async()=>{offset=Math.max(0,offset-30);await review();});$('next').onclick=action(async()=>{offset+=30;await review();});
