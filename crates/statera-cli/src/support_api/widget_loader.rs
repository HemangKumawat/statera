//! Embedded 1-line `<script src="/w.js" data-public-key="..." async>` website widget loader
//! and iframe-isolated `/widget/{public_key}` Support Chat HTML/CSS/JS app (SSE streaming,
//! skeleton loader, typed `statera-widget/v1` postMessage protocol, inline 6-digit OTP gate,
//! live booking reschedule form, citations, talk-to-human escalation, and resolved button).

use statera_store::support_desk::SupportWidgetConfig;

/// 1-line drop-in website launcher served at `GET /w.js` (zero external CDN, zero dependencies).
pub const SUPPORT_WIDGET_LOADER_JS: &str = r#"(function(){
if(window.__stateraSupportWidget)return;
var sc=document.currentScript||document.querySelector('script[data-public-key]');
if(!sc)return;
var pk=sc.getAttribute('data-public-key')||'';
if(!pk){console.error('[StateraWidget] Missing data-public-key');return;}
var origin=(function(){try{return new URL(sc.src).origin;}catch(e){return location.origin;}})();
window.__stateraSupportWidget={pk:pk,origin:origin,open:false};
function globMatch(pat,text){
  var p=pat.toLowerCase(),t=text.toLowerCase(),pi=0,ti=0,star=-1,m=0;
  while(ti<t.length){
    if(pi<p.length&&(p[pi]==='?'||p[pi]===t[ti])){pi++;ti++;}
    else if(pi<p.length&&p[pi]==='*'){star=pi++;m=ti;}
    else if(star!==-1){pi=star+1;ti=++m;}
    else return false;
  }
  while(pi<p.length&&p[pi]==='*')pi++;
  return pi===p.length;
}
function isVisible(cfg,path){
  var exc=cfg.exclude_paths||[],inc=cfg.include_paths||[];
  for(var i=0;i<exc.length;i++)if(exc[i]&&globMatch(exc[i],path))return false;
  if(!inc.length)return true;
  for(var j=0;j<inc.length;j++)if(inc[j]&&globMatch(inc[j],path))return true;
  return false;
}
function pageContext(){
  var h1=document.querySelector('h1'),meta=document.querySelector('meta[name="description"]');
  return{url:location.pathname+location.search,title:document.title||'',summary:((h1?h1.textContent:'')+' '+(meta?meta.getAttribute('content')||'':'')).trim().slice(0,220)};
}
fetch(origin+'/api/v3/support/widget/'+encodeURIComponent(pk)+'/config').then(function(r){return r.json();}).then(function(cfg){
  if(!cfg||!cfg.ok)return;
  var rawAcc=String(cfg.accent_color||'').trim();
  var accent=/^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(rawAcc)?rawAcc:'#0f766e',left=cfg.position==='bottom-left';
  var btn=document.createElement('button');
  btn.type='button';
  btn.setAttribute('aria-label','Open support chat');
  btn.style.cssText='position:fixed;bottom:20px;'+(left?'inset-inline-start:20px;':'inset-inline-end:20px;')+'z-index:2147483000;display:flex;align-items:center;gap:8px;padding:12px 18px;border-radius:999px;border:0;background:'+accent+';color:#fff;font:600 14px/1 system-ui,-apple-system,sans-serif;cursor:pointer;box-shadow:0 10px 28px rgba(0,0,0,.22);transition:transform .15s ease';
  var dot=document.createElement('span');dot.style.cssText='width:9px;height:9px;border-radius:50%;background:#34d399;display:inline-block';
  var lbl=document.createElement('span');lbl.textContent=String(cfg.brand_title||'Support');
  btn.appendChild(dot);btn.appendChild(lbl);
  var wrap=document.createElement('div');
  wrap.style.cssText='display:none;position:fixed;bottom:78px;'+(left?'inset-inline-start:20px;':'inset-inline-end:20px;')+'width:380px;max-width:calc(100vw - 24px);height:580px;max-height:calc(100vh - 104px);z-index:2147483000;border-radius:16px;overflow:hidden;box-shadow:0 18px 48px rgba(0,0,0,.28);border:1px solid rgba(15,23,42,.12);background:#fff';
  var ifr=document.createElement('iframe');
  ifr.src=origin+'/widget/'+encodeURIComponent(pk);
  ifr.title=cfg.brand_title||'Support Chat';
  ifr.setAttribute('sandbox','allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox');
  ifr.style.cssText='width:100%;height:100%;border:0;display:block';
  wrap.appendChild(ifr);
  var ready=false,open=false;
  function send(type,payload){if(ready&&ifr.contentWindow)ifr.contentWindow.postMessage({protocol:'statera-widget/v1',type:type,payload:payload},origin);}
  function syncVisibility(){var ok=isVisible(cfg,location.pathname);btn.style.display=ok?'flex':'none';if(!ok){wrap.style.display='none';open=false;}}
  window.addEventListener('message',function(ev){
    if(ev.origin!==origin||!ev.data||ev.data.protocol!=='statera-widget/v1')return;
    if(ev.data.type==='IFRAME_READY'){ready=true;send('INIT_WIDGET',{pk:pk,context:pageContext()});}
    if(ev.data.type==='CLOSE'){open=false;wrap.style.display='none';}
  });
  btn.onclick=function(){open=!open;wrap.style.display=open?'block':'none';if(open){send('SHOW_SKELETON',{durationMs:260});send('PAGE_CONTEXT',pageContext());}};
  var origPush=history.pushState;history.pushState=function(){var r=origPush.apply(this,arguments);syncVisibility();send('PAGE_CONTEXT',pageContext());return r;};
  window.addEventListener('popstate',function(){syncVisibility();send('PAGE_CONTEXT',pageContext());});
  document.body.appendChild(wrap);document.body.appendChild(btn);syncVisibility();
}).catch(function(e){console.warn('[StateraWidget] init skipped:',e);});
})();"#;

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Self-contained iframe chat app served at `GET /widget/{public_key}`.
pub fn render_widget_iframe_html(
    cfg: &SupportWidgetConfig,
    legal: Option<&statera_store::compliance_2027_store::CompanyLegalProfileRow>,
) -> String {
    let dark = cfg.theme_mode == "obsidian";
    let (bg, surf, ink, muted, border) = if dark {
        ("#0c0e12", "#151921", "#f3f4f6", "#9ca3af", "#262c36")
    } else {
        ("#f7f6f2", "#ffffff", "#15181c", "#5b6472", "#e2dfd7")
    };
    let brand = esc_html(&cfg.brand_title);
    let welcome = esc_html(&cfg.welcome_message);
    let raw_acc = cfg.accent_color.trim();
    let accent = if (raw_acc.len() == 4 || raw_acc.len() == 7)
        && raw_acc.starts_with('#')
        && raw_acc[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        raw_acc.to_owned()
    } else {
        "#0f766e".to_owned()
    };
    let pk = esc_html(&cfg.public_key);
    let slug = esc_html(&cfg.support_portal_slug);
    let safe_href = |u: &str| {
        let t = u.trim();
        let ok = (t.starts_with("https://") || t.starts_with("http://") || (t.starts_with('/') && !t.starts_with("//")))
            && !t.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '\\'));
        ok.then(|| esc_html(t))
    };
    let mut legal_parts = Vec::new();
    if let Some(lp) = legal {
        if let Some(u) = safe_href(&lp.impressum_url) { legal_parts.push(format!(r#"<a href="{u}" target="_blank" rel="noopener noreferrer">Impressum (§ 5 DDG)</a>"#)); }
        if let Some(u) = safe_href(&lp.datenschutz_url) { legal_parts.push(format!(r#"<a href="{u}" target="_blank" rel="noopener noreferrer">Datenschutz (DSGVO)</a>"#)); }
        if let Some(u) = safe_href(&lp.bfsg_statement_url) { legal_parts.push(format!(r#"<a href="{u}" target="_blank" rel="noopener noreferrer">Barrierefreiheit (BFSG)</a>"#)); }
    }
    legal_parts.push(format!(r#"<a href="/widerruf?company_id={}" target="_blank" rel="noopener noreferrer">Vertrag widerrufen (§ 356a BGB)</a>"#, cfg.company_id));
    let legal_footer = format!(
        r#"<footer aria-label="Rechtliche Hinweise" style="display:flex;flex-wrap:wrap;gap:8px;padding:6px 12px;font-size:10.5px;color:var(--muted);background:var(--surf);border-top:1px solid var(--bd)">{}</footer>"#,
        legal_parts.join(" · ")
    );

    format!(
        r##"<!doctype html>
<html lang="de"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{brand}</title>
<style>
:root{{--bg:{bg};--surf:{surf};--ink:{ink};--muted:{muted};--bd:{border};--acc:{accent}}}
*{{box-sizing:border-box}}body{{margin:0;height:100vh;display:flex;flex-direction:column;background:var(--bg);color:var(--ink);font:14px/1.45 system-ui,-apple-system,sans-serif}}
.hd{{display:flex;align-items:center;justify-content:space-between;padding:12px 14px;background:var(--acc);color:#fff}}
.hd-t{{margin:0;font-weight:700;font-size:14.5px}}.hd-s{{font-size:11px;opacity:.88}}
footer a{{color:var(--muted);text-decoration:underline}}
.hd-b{{background:rgba(255,255,255,.18);border:0;color:#fff;border-radius:8px;padding:4px 9px;cursor:pointer;font-size:12px}}
.bar{{display:flex;gap:6px;padding:7px 12px;background:var(--surf);border-bottom:1px solid var(--bd);font-size:11.5px;align-items:center}}
.pill{{border:1px solid var(--bd);background:transparent;color:var(--ink);border-radius:999px;padding:3px 9px;cursor:pointer;font-size:11.5px}}
.pill:hover{{border-color:var(--acc);color:var(--acc)}}
.log{{flex:1;overflow-y:auto;padding:12px;display:flex;flex-direction:column;gap:10px}}
.msg{{max-width:86%;padding:9px 12px;border-radius:12px;white-space:pre-wrap;word-break:break-word;font-size:13.5px}}
.msg.ai,.msg.agent{{align-self:flex-start;background:var(--surf);border:1px solid var(--bd)}}
.msg.visitor{{align-self:flex-end;background:var(--acc);color:#fff}}
.msg.sys{{align-self:center;font-size:11.5px;color:var(--muted);background:transparent;padding:2px 8px}}
.cites{{display:flex;flex-wrap:wrap;gap:4px;margin-top:6px}}.cite{{font-size:10.5px;padding:2px 6px;border-radius:6px;background:rgba(15,118,110,.12);color:var(--acc);font-weight:600}}
.card{{margin:0 12px 8px;padding:10px;border-radius:10px;background:var(--surf);border:1px solid var(--acc);display:none;flex-direction:column;gap:6px;font-size:12.5px}}
.card.show{{display:flex}}.row{{display:flex;gap:6px}}.inp{{flex:1;padding:7px 9px;border:1px solid var(--bd);border-radius:8px;background:var(--bg);color:var(--ink);font:inherit;min-width:0}}
.btn{{padding:7px 12px;border:0;border-radius:8px;background:var(--acc);color:#fff;font-weight:600;cursor:pointer;font-size:12.5px}}
.btn:disabled{{opacity:.5;cursor:default}}
.comp{{display:flex;gap:6px;padding:10px;background:var(--surf);border-top:1px solid var(--bd)}}
.skel{{height:42px;border-radius:10px;background:linear-gradient(90deg,var(--bd) 25%,var(--surf) 50%,var(--bd) 75%);background-size:200% 100%;animation:sh 1.2s infinite}}
@keyframes sh{{0%{{background-position:200% 0}}100%{{background-position:-200% 0}}}}
</style></head><body>
<div class="hd"><div><h1 class="hd-t">{brand}</h1><div class="hd-s" id="st">KI-Assistent (EU AI Act Art. 50) · Antwortet automatisch</div></div><button type="button" class="hd-b" id="cls" aria-label="Chat schließen" title="Close">✕</button></div>
<div class="bar" role="note" aria-label="AI Transparency Notice" style="background:rgba(15,118,110,.08);font-size:11px;color:var(--muted)"><span>Hinweis nach Art. 50 EU AI Act: Sie chatten mit einem KI-System.</span></div>
<div class="bar"><button type="button" class="pill" id="hum">Mit Mensch sprechen</button><button type="button" class="pill" id="res">Gelöst ✓</button><a class="pill" href="/support/{slug}" target="_blank" rel="noopener" style="margin-inline-start:auto;text-decoration:none">Portal ↗</a></div>
<main style="flex:1;display:flex;flex-direction:column;min-height:0">
<div class="log" id="log" role="log" aria-live="polite" aria-relevant="additions"><div class="msg ai">{welcome}</div></div>
<div class="card" id="otpCard">
  <strong>🔐 6-stellige OTP-Bestätigung (Buchung / Rechnung)</strong>
  <div class="row"><input class="inp" id="otpEmail" type="email" aria-label="E-Mail-Adresse für Bestätigungscode" placeholder="ihre@email.de"><button class="btn" id="otpSend" type="button">Code senden</button></div>
  <div class="row" id="otpVerifyRow" style="display:none"><input class="inp" id="otpCode" maxlength="6" aria-label="6-stelliger Bestätigungscode" placeholder="6-stelliger Code"><button class="btn" id="otpVerify" type="button">Prüfen</button></div>
  <div id="otpNote" role="status" aria-live="polite" style="font-size:11.5px;color:var(--muted)"></div>
</div>
<div class="card" id="bookCard">
  <strong>📅 Reservierung live umbuchen</strong>
  <select class="inp" id="bookSel" aria-label="Reservierung auswählen"></select>
  <div class="row"><input class="inp" id="bookDate" type="date" aria-label="Neues Datum"><input class="inp" id="bookStart" aria-label="Startzeit" value="20:00" style="max-width:84px"><input class="inp" id="bookEnd" aria-label="Endzeit" value="22:00" style="max-width:84px"></div>
  <button class="btn" id="bookSave" type="button">Umbuchung bestätigen</button>
</div>
<form class="comp" id="f"><input class="inp" id="q" aria-label="Nachricht an den Support-Assistenten" placeholder="Frage stellen (z.B. Allergene, Parken, Buchung umbuchen)..." autocomplete="off"><button class="btn" id="snd" type="submit">Senden</button></form>
</main>{legal_footer}
<script>
(function(){{
function ssGet(k){{try{{return sessionStorage.getItem(k)||"";}}catch(_){{return "";}}}}
function ssSet(k,v){{try{{sessionStorage.setItem(k,v);}}catch(_){{}}}}
var PK="{pk}",SKEY="statera_sup_tok_"+PK,token=ssGet(SKEY),ctx={{url:"/",title:"",summary:""}},es=null,seenIds={{}};
var log=document.getElementById("log"),q=document.getElementById("q"),stEl=document.getElementById("st");
function addMsg(role,text,cites,id){{
  if(id&&seenIds[id])return;if(id)seenIds[id]=1;
  var d=document.createElement("div");d.className="msg "+role;if(role==="sys")d.setAttribute("role","status");d.textContent=text;
  if(cites&&cites.length){{var c=document.createElement("div");c.className="cites";cites.forEach(function(ci){{var sp=document.createElement("span");sp.className="cite";sp.textContent="✓ "+(ci.title||ci);c.appendChild(sp);}});d.appendChild(c);}}
  log.appendChild(d);log.scrollTop=log.scrollHeight;
}}
function connectSse(){{
  if(!token||es)return;
  es=new EventSource("/api/v3/support/widget/"+encodeURIComponent(PK)+"/stream/"+encodeURIComponent(token));
  es.addEventListener("support_reply",function(ev){{try{{var m=JSON.parse(ev.data);addMsg(m.sender_role||"agent",m.body||"",m.citations||[],m.id);}}catch(e){{}}}});
}}
function showBookings(list){{
  var bc=document.getElementById("bookCard"),sel=document.getElementById("bookSel");
  if(!list||!list.length){{bc.classList.remove("show");return;}}
  sel.innerHTML="";list.forEach(function(b){{var o=document.createElement("option");o.value=b.id;o.textContent="#"+b.id+" · "+b.res_date+" "+b.start_time+" ("+b.party_size+"p · "+b.table_label+")";o.dataset.date=b.res_date;sel.appendChild(o);}});
  document.getElementById("bookDate").value=list[0].res_date;bc.classList.add("show");
}}
window.addEventListener("message",function(ev){{
  if(ev.source!==window.parent||!ev.data||ev.data.protocol!=="statera-widget/v1")return;
  if(ev.data.type==="INIT_WIDGET"||ev.data.type==="PAGE_CONTEXT"){{var pl=ev.data.payload;if(pl&&typeof pl==="object")ctx=pl.context||pl||ctx;}}
  if(ev.data.type==="SHOW_SKELETON"){{var pl=ev.data.payload;var sk=document.createElement("div");sk.className="skel";log.appendChild(sk);setTimeout(function(){{sk.remove();}},(pl&&pl.durationMs)||250);}}
}});
if(window.parent!==window)window.parent.postMessage({{protocol:"statera-widget/v1",type:"IFRAME_READY"}}, "*");
document.getElementById("cls").onclick=function(){{if(window.parent!==window)window.parent.postMessage({{protocol:"statera-widget/v1",type:"CLOSE"}}, "*");}};
document.getElementById("f").onsubmit=function(e){{
  e.preventDefault();var m=q.value.trim();if(!m)return;q.value="";addMsg("visitor",m);
  var sk=document.createElement("div");sk.className="skel";log.appendChild(sk);log.scrollTop=log.scrollHeight;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/message",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:token||null,message:m,page_url:ctx.url,page_title:ctx.title,page_summary:ctx.summary}})}})
  .then(function(r){{return r.json();}}).then(function(j){{
    sk.remove();if(j.session_token){{token=j.session_token;ssSet(SKEY,token);connectSse();}}
    if(j.reply)addMsg(j.escalated?"agent":"ai",j.reply,j.citations||[],j.reply_message_id);
    if(j.needs_otp)document.getElementById("otpCard").classList.add("show");
    if(j.verified_bookings&&j.verified_bookings.length)showBookings(j.verified_bookings);
    if(j.escalated)stEl.textContent="Team-Mitarbeiter übernimmt live";
  }}).catch(function(){{sk.remove();addMsg("sys","Verbindungsfehler — bitte erneut versuchen.");}});
}};
document.getElementById("otpSend").onclick=function(){{
  var em=document.getElementById("otpEmail").value.trim();if(!em)return;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/otp/request",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:token||null,email:em,channel:"email"}})}})
  .then(function(r){{return r.json();}}).then(function(j){{
    if(j.session_token){{token=j.session_token;ssSet(SKEY,token);connectSse();}}
    if(j.ok){{document.getElementById("otpVerifyRow").style.display="flex";document.getElementById("otpNote").textContent=j.dev_code_echo?("Sandbox OTP: "+j.dev_code_echo):"6-stelliger Code wurde an "+em+" gesendet.";}}
    else document.getElementById("otpNote").textContent=j.error||"Fehler";
  }}).catch(function(){{document.getElementById("otpNote").textContent="Verbindungsfehler — bitte erneut versuchen.";}});
}};
document.getElementById("otpVerify").onclick=function(){{
  var code=document.getElementById("otpCode").value.trim();if(!code||!token)return;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/otp/verify",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:token,code:code}})}})
  .then(function(r){{return r.json();}}).then(function(j){{
    if(j.verified){{document.getElementById("otpCard").classList.remove("show");addMsg("sys","✓ Identität bestätigt ("+j.verified_email+")");showBookings(j.bookings||[]);}}
    else document.getElementById("otpNote").textContent="Code ungültig ("+(j.attempts_remaining||0)+" Versuche übrig).";
  }}).catch(function(){{document.getElementById("otpNote").textContent="Prüfung fehlgeschlagen — bitte erneut versuchen.";}});
}};
document.getElementById("bookSave").onclick=function(){{
  var id=Number(document.getElementById("bookSel").value),dt=document.getElementById("bookDate").value,s=document.getElementById("bookStart").value,e=document.getElementById("bookEnd").value;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/booking/reschedule",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:token,reservation_id:id,new_date:dt,new_start_time:s,new_end_time:e}})}})
  .then(function(r){{return r.json();}}).then(function(j){{
    if(j.ok){{document.getElementById("bookCard").classList.remove("show");addMsg("ai","✓ Reservierung #"+j.reservation.id+" erfolgreich auf "+j.reservation.res_date+" "+j.reservation.start_time+"–"+j.reservation.end_time+" umgebucht!");}}
    else addMsg("sys","Umbuchung nicht möglich: "+(j.error||"Konflikt"));
  }}).catch(function(){{addMsg("sys","Verbindungsfehler bei der Umbuchung — bitte erneut versuchen.");}});
}};
document.getElementById("hum").onclick=function(){{
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/escalate",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:token||null,reason:"Visitor clicked Talk to human"}})}})
  .then(function(r){{return r.json();}}).then(function(j){{if(j.session_token){{token=j.session_token;ssSet(SKEY,token);connectSse();}}stEl.textContent="Team-Mitarbeiter übernimmt live";addMsg("sys","✓ An unser Team übergeben.");}})
  .catch(function(){{addMsg("sys","Verbindungsfehler — bitte erneut versuchen.");}});
}};
document.getElementById("res").onclick=function(){{
  if(!token)return;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/resolve",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:token}})}})
  .then(function(r){{if(!r.ok)throw new Error();addMsg("sys","✓ Danke! Als gelöst markiert.");}})
  .catch(function(){{addMsg("sys","Konnte Status nicht speichern — bitte erneut versuchen.");}});
}};
if(token)connectSse();
}})();
</script></body></html>"##
    )
}
