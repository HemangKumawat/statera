//! Branded Customer Support Portal (`GET /support` & `GET /support/{slug}` & custom-domain
//! Host-header routing): live KB search, public threads, 6-digit email OTP sign-in for private
//! tickets, and embedded `/w.js` AI support launcher.

use std::fmt::Write as _;

use statera_store::support_desk::{SupportKbDocRow, SupportTicketRow, SupportWidgetConfig};

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn sanitize_hex_color(raw: &str) -> String {
    let s = raw.trim();
    let ok = (s.len() == 4 || s.len() == 7) && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if ok { s.to_owned() } else { "#0f766e".to_owned() }
}

pub fn render_support_portal_html(
    cfg: &SupportWidgetConfig,
    public_tickets: &[SupportTicketRow],
    kb_docs: &[SupportKbDocRow],
) -> String {
    let brand = esc_html(&cfg.brand_title);
    let company = esc_html(&cfg.company_name);
    let accent = sanitize_hex_color(&cfg.accent_color);
    let pk = esc_html(&cfg.public_key);
    let slug = esc_html(&cfg.support_portal_slug);
    let domain_badge = if cfg.dns_verified && !cfg.custom_domain.is_empty() {
        format!("Verified Custom Domain: {}", esc_html(&cfg.custom_domain))
    } else {
        format!("Hosted Support Portal · /support/{slug}")
    };

    let mut kb_cards = String::new();
    for d in kb_docs.iter().take(12) {
        let excerpt: String = d.body_text.chars().take(220).collect();
        let _ = write!(
            kb_cards,
            r#"<article class="card" data-q="{}"><div class="meta">{}</div><h3>{}</h3><p>{}</p></article>"#,
            esc_html(&format!("{} {}", d.title, excerpt).to_ascii_lowercase()),
            esc_html(&d.category),
            esc_html(&d.title),
            esc_html(&excerpt),
        );
    }

    let mut ticket_rows = String::new();
    for t in public_tickets {
        let _ = write!(
            ticket_rows,
            r#"<div class="trow"><div><strong>{} · {}</strong><div class="muted">{}</div></div><span class="badge">{}</span></div>"#,
            esc_html(&t.ticket_number),
            esc_html(&t.subject),
            esc_html(&t.body.chars().take(180).collect::<String>()),
            esc_html(&t.status),
        );
    }

    format!(
        r##"<!doctype html>
<html lang="de"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{brand} — Help Portal</title>
<style>
:root{{--acc:{accent};--bg:#f7f6f2;--surf:#fff;--ink:#14181f;--muted:#5b6472;--bd:#e2dfd7}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--ink);font:15px/1.5 system-ui,-apple-system,sans-serif}}
.hero{{background:var(--acc);color:#fff;padding:36px 20px 44px}}.in{{max-width:960px;margin:0 auto}}
.hero h1{{margin:0 0 6px;font-size:28px}}.hero p{{margin:0 0 18px;opacity:.92}}
.search{{width:100%;max-width:560px;padding:12px 16px;border:0;border-radius:12px;font:inherit;box-shadow:0 8px 24px rgba(0,0,0,.16)}}
.main{{max-width:960px;margin:-20px auto 60px;padding:0 20px;display:grid;gap:20px}}
.panel{{background:var(--surf);border:1px solid var(--bd);border-radius:14px;padding:20px}}
.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(260px,1fr));gap:14px}}
.card{{border:1px solid var(--bd);border-radius:10px;padding:14px;background:var(--bg)}}
.card h3{{margin:4px 0 6px;font-size:15px}}.card p{{margin:0;font-size:13px;color:var(--muted)}}
.meta{{font-size:11px;font-weight:700;text-transform:uppercase;color:var(--acc)}}
.trow{{display:flex;justify-content:space-between;align-items:flex-start;gap:12px;padding:12px 0;border-bottom:1px solid var(--bd)}}
.trow:last-child{{border-bottom:0}}.muted{{color:var(--muted);font-size:13px}}
.badge{{padding:3px 9px;border-radius:999px;background:rgba(15,118,110,.12);color:var(--acc);font-size:12px;font-weight:600;white-space:nowrap}}
.row{{display:flex;gap:8px;flex-wrap:wrap;margin-top:10px}}.inp{{flex:1;min-width:180px;padding:9px 12px;border:1px solid var(--bd);border-radius:8px;font:inherit}}
.btn{{padding:9px 16px;border:0;border-radius:8px;background:var(--acc);color:#fff;font-weight:600;cursor:pointer;font:inherit}}
</style></head><body>
<header class="hero"><div class="in">
  <div style="font-size:12px;opacity:.85;margin-bottom:6px">{company} · {domain_badge}</div>
  <h1>{brand}</h1>
  <p>Sofortige Antworten aus unseren geprüften Hausinfos, Live-Speisekarte & Kunden-Tickets.</p>
  <input class="search" id="search" placeholder="Wissensdatenbank durchsuchen (z.B. Allergene, Parkplätze, Hochzeit, Umbuchung)...">
</div></header>
<main class="main">
  <section class="panel"><h2 style="margin:0 0 12px;font-size:18px">Wissensdatenbank & Live-Infos</h2><div class="grid" id="kbGrid">{kb_cards}</div></section>
  <section class="panel"><h2 style="margin:0 0 8px;font-size:18px">Öffentliche Antworten & Threads</h2><div id="pubList">{ticket_rows}</div></section>
  <section class="panel">
    <h2 style="margin:0 0 6px;font-size:18px">🔐 Meine privaten Tickets (6-stelliger E-Mail-OTP)</h2>
    <p class="muted" style="margin:0 0 10px">Kein Passwort nötig: E-Mail bestätigen, um eigene Tickets zu sehen oder ein neues Ticket zu eröffnen.</p>
    <div class="row"><input class="inp" id="pEmail" type="email" placeholder="ihre@email.de"><button class="btn" id="pSend" type="button">OTP-Code senden</button></div>
    <div class="row" id="pCodeRow" style="display:none"><input class="inp" id="pCode" maxlength="6" placeholder="6-stelliger Code"><button class="btn" id="pVerify" type="button">Anmelden</button></div>
    <div id="pMsg" class="muted" style="margin-top:8px"></div>
    <div id="privArea" style="display:none;margin-top:14px">
      <div id="privList"></div>
      <h3 style="font-size:15px;margin:14px 0 6px">Neues Ticket erstellen</h3>
      <div class="row"><input class="inp" id="tSubj" placeholder="Betreff"><input class="inp" id="tBody" placeholder="Wie können wir helfen?"><button class="btn" id="tCreate" type="button">Ticket senden</button></div>
    </div>
  </section>
</main>
<script src="/w.js" data-public-key="{pk}" async></script>
<script>
(function(){{
var PK="{pk}",tok="",pMsg=document.getElementById("pMsg");
document.getElementById("search").oninput=function(e){{
  var s=e.target.value.trim().toLowerCase();
  document.querySelectorAll("#kbGrid .card").forEach(function(c){{c.style.display=!s||c.dataset.q.indexOf(s)!==-1?"block":"none";}});
}};
function loadPriv(){{
  fetch("/api/v3/support/portal/tickets?public_key="+encodeURIComponent(PK)+"&session_token="+encodeURIComponent(tok))
  .then(function(r){{return r.json();}}).then(function(j){{
    var list=document.getElementById("privList");list.innerHTML="";
    (j.tickets||[]).forEach(function(t){{
      var div=document.createElement("div");div.className="trow";
      var left=document.createElement("div"),st=document.createElement("strong"),bd=document.createElement("div"),sp=document.createElement("span");
      st.textContent=(t.ticket_number||"")+" · "+(t.subject||"");
      bd.className="muted";bd.textContent=t.body||"";
      left.appendChild(st);left.appendChild(bd);
      sp.className="badge";sp.textContent=(t.status||"")+" ("+(t.visibility||"")+")";
      div.appendChild(left);div.appendChild(sp);
      list.appendChild(div);
    }});
  }});
}}
document.getElementById("pSend").onclick=function(){{
  var em=document.getElementById("pEmail").value.trim();if(!em)return;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/otp/request",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{email:em,channel:"email"}})}})
  .then(function(r){{return r.json();}}).then(function(j){{
    if(j.ok){{tok=j.session_token;document.getElementById("pCodeRow").style.display="flex";pMsg.textContent=j.dev_code_echo?("Sandbox OTP: "+j.dev_code_echo):"Code an "+em+" gesendet.";}}
    else pMsg.textContent=j.error||"Fehler";
  }});
}};
document.getElementById("pVerify").onclick=function(){{
  var code=document.getElementById("pCode").value.trim();if(!code||!tok)return;
  fetch("/api/v3/support/widget/"+encodeURIComponent(PK)+"/otp/verify",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{session_token:tok,code:code}})}})
  .then(function(r){{return r.json();}}).then(function(j){{
    if(j.verified){{pMsg.textContent="✓ Angemeldet als "+j.verified_email;document.getElementById("privArea").style.display="block";loadPriv();}}
    else pMsg.textContent="Ungültiger Code";
  }});
}};
document.getElementById("tCreate").onclick=function(){{
  var subj=document.getElementById("tSubj").value.trim(),body=document.getElementById("tBody").value.trim();if(!subj||!tok)return;
  fetch("/api/v3/support/portal/tickets",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{public_key:PK,session_token:tok,subject:subj,body:body,visibility:"private"}})}})
  .then(function(r){{return r.json();}}).then(function(j){{if(j.ok){{document.getElementById("tSubj").value="";document.getElementById("tBody").value="";loadPriv();}}}});
}};
}})();
</script></body></html>"##
    )
}
