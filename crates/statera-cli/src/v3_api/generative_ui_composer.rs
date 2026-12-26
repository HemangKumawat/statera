//! Profile-isolated deterministic `OpenUI` Lang composer (`root = Surface(...)`).
//!
//! Filters every prompt branch, checklist step, metric tile, and `ActionStrip` button
//! strictly against the company's live `enabled_modules` so NGO, University Science Lab,
//! Agency, or Minimal Books workspaces NEVER see Fiskaly TSE, Tip-Pool, or POS controls.

use statera_core::banking::Role;

pub(super) struct LiveGroundFacts {
    pub company_name: String,
    pub docs_count: usize,
    pub inbox_count: usize,
    pub contacts_count: usize,
    pub bookings_count: usize,
    pub mail_connected: bool,
    pub tse_count: usize,
    pub enabled_modules: Vec<String>,
    pub recent_docs: Vec<(String, String, String)>,
    pub upcoming_bookings: Vec<(String, String, u64)>,
}

impl LiveGroundFacts {
    pub(super) fn has_mod(&self, slug: &str) -> bool {
        self.enabled_modules.iter().any(|m| m == slug)
    }

    pub(super) fn has_any_ngo(&self) -> bool {
        self.enabled_modules.iter().any(|m| m.starts_with("ngo-"))
    }
}

pub(super) fn esc_lang(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
        .chars()
        .take(180)
        .collect()
}

pub(super) fn sanitize_openui_prompt_spec(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || (!c.is_control() && c != '\u{007f}'))
        .take(4_000)
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty()
        || trimmed.to_ascii_lowercase().contains("</untrusted_user_input>")
        || trimmed.to_ascii_lowercase().contains("<untrusted_user_input>")
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn format_action_strip(buttons: &[String]) -> String {
    let quoted: Vec<String> = buttons.iter().map(|b| format!("\"{}\"", esc_lang(b))).collect();
    format!("ActionStrip([{}])", quoted.join(", "))
}

pub(super) fn compose_grounded_openui(prompt: &str, f: &LiveGroundFacts, role: Role) -> (String, String) {
    let low = prompt.trim().to_ascii_lowercase();
    let co = esc_lang(&f.company_name);
    let tax_only = matches!(role, Role::TaxAdvisor | Role::Betriebspruefer);
    let has_pos = f.has_mod("hospitality-pos");
    let has_team = f.has_mod("team-hr-de");
    let has_banquet = f.has_mod("banquet-events");
    let has_inbox = f.has_mod("inbox-crm");
    let can_task = f.has_mod("projects-field");
    let form_action = if can_task { "create_task" } else { "create_note" };

    if !tax_only
        && has_pos
        && (low.contains("tip") || low.contains("trinkgeld") || low.contains("split") || low.contains("shift") || low.contains("pool") || low.contains("aufteil"))
    {
        let mut btns = Vec::new();
        if has_banquet {
            btns.push("Event Quote Calculator|prompt:Build an event pricing calculator".to_owned());
        }
        if has_team {
            btns.push("Open Team & Shifts|navigate:team".to_owned());
        }
        btns.push("Workspace Pulse|prompt:How is business today?".to_owned());
        let code = format!(
            "root = Surface(\"Shift Tip-Pool & Revenue Split\", \"{co} · Instant interactive team calculator\", \"Interactive Tool\", [hero, calc, actions])\n\
             hero = HeroBanner(\"Fair shift splits in 2 seconds\", \"Adjust total pot, team headcount, and kitchen share — every person's exact Euro share updates live.\", \"calm\")\n\
             calc = SplitCalculator(\"Evening Shift Tip Pool\", 480, 6, 25, \"Kitchen Share %\")\n\
             actions = {}",
            format_action_strip(&btns)
        );
        return ("Shift Tip-Pool Calculator".to_owned(), code);
    }

    if !tax_only
        && has_banquet
        && (low.contains("calc") || low.contains("quote") || low.contains("event") || low.contains("pricing") || low.contains("banquet") || low.contains("kalkul") || low.contains("angebot"))
    {
        let mut btns = vec![
            "Open Banquet Calendar|navigate:banquet".to_owned(),
            "Open Documents Vault|navigate:documents".to_owned(),
        ];
        if has_pos {
            btns.push("Tip-Pool Splitter|prompt:Build a shift tip-pool splitter".to_owned());
        }
        let code = format!(
            "root = Surface(\"Interactive Event & Menu Quote Calculator\", \"{co} · Live German 7%/19% USt split\", \"Interactive Tool\", [hero, calc, form, actions])\n\
             hero = HeroBanner(\"Price an event in seconds\", \"Slide guest count, food & drink rates to see exact German 7%/19% VAT, net, and gross totals live.\", \"calm\")\n\
             calc = EventCalculator(\"Banquet & Catering Pricing\", 60, 48, 26, 7, 19)\n\
             form = QuickActionForm(\"Save Follow-up for This Quote\", \"{form_action}\", [\"Title\", \"Notes\"], \"Save Quote Follow-up\")\n\
             actions = {}",
            format_action_strip(&btns)
        );
        return ("Event & Menu Quote Calculator".to_owned(), code);
    }

    if !tax_only
        && (low.contains("setup") || low.contains("set up") || low.contains("connect") || low.contains("gmail") || low.contains("microsoft") || low.contains("email") || low.contains("tse") || low.contains("start") || low.contains("onboard") || low.contains("einricht"))
    {
        let mut steps: Vec<String> = Vec::new();
        let mut done_steps = 0_usize;
        if has_inbox {
            if f.mail_connected {
                done_steps += 1;
                steps.push("done:Business mailbox connected (live sync active)".to_owned());
            } else {
                steps.push("todo:Connect Gmail, Microsoft 365 (OAuth2), or IONOS mailbox".to_owned());
            }
        }
        if has_pos {
            if f.tse_count > 0 {
                done_steps += 1;
                steps.push("done:BSI TSE fiscal register linked".to_owned());
            } else {
                steps.push("todo:Connect Fiskaly Cloud TSE v2 (API Key + Secret)".to_owned());
            }
        }
        if f.docs_count > 0 {
            done_steps += 1;
            steps.push("done:GoBD Document Vault active with archived files".to_owned());
        } else {
            steps.push("todo:Drop your first PDF receipt or invoice into Documents Vault".to_owned());
        }
        steps.push("todo:Review active workspace modules & chart of accounts".to_owned());
        let total = steps.len().max(1);
        let pct = (done_steps * 100) / total;
        let checklist_lit = steps.iter().map(|s| format!("\"{}\"", esc_lang(s))).collect::<Vec<_>>().join(", ");

        let mut btns = Vec::new();
        if has_inbox {
            btns.push("Connect Gmail / Microsoft 365|open_mailbox".to_owned());
        }
        if has_pos {
            btns.push("Auto-Provision Fiskaly TSE|navigate:pos".to_owned());
        }
        if f.has_any_ngo() {
            btns.push("Open NGO Workspace|navigate:ngo".to_owned());
        }
        if f.has_mod("science-lab-ops") {
            btns.push("Open Science Lab|navigate:science".to_owned());
        }
        btns.push("Open Accounting|navigate:accounting".to_owned());
        btns.push("Open App Store|navigate:apps".to_owned());
        btns.push("Open Settings & Backups|navigate:trust".to_owned());

        let code = format!(
            "root = Surface(\"Guided Workspace Setup\", \"{co} · Tailored launchpad\", \"Guided Setup\", [hero, ring, list, actions])\n\
             hero = HeroBanner(\"Get {co} running cleanly\", \"Only modules enabled for your organization are shown below.\", \"live\")\n\
             ring = ProgressRing(\"Workspace Readiness\", {pct}, \"{done_steps} of {total} milestones active\")\n\
             list = Checklist(\"Launch Readiness\", [{checklist_lit}])\n\
             actions = {}",
            format_action_strip(&btns)
        );
        return ("Guided Workspace Setup".to_owned(), code);
    }

    if low.contains("tax") || low.contains("datev") || low.contains("gobd") || low.contains("invoice") || low.contains("steuer") || low.contains("rechnung") || low.contains("accounting") {
        let mut doc_rows = Vec::new();
        for (name, folder, date) in f.recent_docs.iter().take(12) {
            doc_rows.push(format!("[\"{}\", \"{}\", \"{}\"]", esc_lang(name), esc_lang(folder), esc_lang(date)));
        }
        if doc_rows.is_empty() {
            doc_rows.push("[\"No archived documents yet\", \"Upload a PDF in Documents\", \"-\"]".to_owned());
        }
        let rows_lit = doc_rows.join(", ");
        let m2_tile = if has_pos {
            format!("m2 = MetricTile(\"Fiscal TSE Registers\", \"{}\", \"KassenSichV / DSFinV-K ready\", \"calm\")", f.tse_count)
        } else {
            format!("m2 = MetricTile(\"Workspace Modules\", \"{}\", \"Strictly isolated per profile\", \"calm\")", f.enabled_modules.len())
        };
        let code = format!(
            "root = Surface(\"Accounting, GoBD & Tax Advisor View\", \"{co} · Live compliance & archive snapshot\", \"GoBD Ready\", [hero, grid, tbl, actions])\n\
             hero = HeroBanner(\"Clean books, one-click Steuerberater packs\", \"All archived PDFs are cryptographically signed, auto-sorted, and ready for 38-col DATEV EXTF & Excel export.\", \"calm\")\n\
             grid = SectionGrid([m1, m2, m3])\n\
             m1 = MetricTile(\"GoBD Documents\", \"{}\", \"Auto-sorted & hash-chained\", \"ok\")\n\
             {m2_tile}\n\
             m3 = MetricTile(\"Active Modules\", \"{}\", \"Strictly gated per workspace\", \"calm\")\n\
             tbl = FilterableTable(\"Searchable GoBD Vault Documents\", [\"Document\", \"Folder\", \"Date\"], [{rows_lit}])\n\
             actions = ActionStrip([\"Open Accounting & DATEV|navigate:accounting\", \"Open Documents Vault|navigate:documents\", \"Open Settings & Audit Packs|navigate:trust\"])",
            f.docs_count, f.enabled_modules.len(),
        );
        return ("Accounting & GoBD Tax View".to_owned(), code);
    }

    if !tax_only && (low.contains("build") || low.contains("tracker") || low.contains("checklist") || low.contains("mini-app") || low.contains("form") || low.contains("tool") || low.contains("haccp") || low.contains("board") || low.contains("kanban") || low.contains("erstell")) {
        let clean_title = esc_lang(prompt.trim());
        let mut btns = Vec::new();
        if can_task { btns.push("Open Projects & Tasks|navigate:projects".to_owned()); }
        if has_inbox { btns.push("Open Contacts|navigate:contacts".to_owned()); }
        btns.push("Open Documents Vault|navigate:documents".to_owned());
        btns.push("Workspace Pulse|prompt:How is business today?".to_owned());
        let code = format!(
            "root = Surface(\"{clean_title}\", \"{co} · Custom interactive mini-app (pin to Overview or Sidebar)\", \"Mini-App\", [hero, board, list, form, actions])\n\
             hero = HeroBanner(\"Your custom workspace mini-app is live\", \"Move cards across stages, tick checklist steps, log live records into Statera, or Pin this tool to your dashboard.\", \"calm\")\n\
             board = MiniKanban(\"Live Operations Board\", [\"todo|Verify opening readiness|Lead\", \"doing|Daily walk-through & quality check|Ops\", \"done|Previous cycle closed cleanly|Verified\"])\n\
             list = Checklist(\"Working Checklist\", [\"todo:Confirm owner & handoff\", \"todo:Verify key items\", \"todo:Log follow-ups directly via the form below\"])\n\
             form = QuickActionForm(\"Log Entry into Statera\", \"{form_action}\", [\"Title\", \"Details\"], \"Save to Workspace\")\n\
             actions = {}",
            format_action_strip(&btns)
        );
        return (prompt.trim().chars().take(60).collect(), code);
    }

    compose_pulse_openui(f, role)
}

fn compose_pulse_openui(f: &LiveGroundFacts, role: Role) -> (String, String) {
    let co = esc_lang(&f.company_name);
    let tax_only = matches!(role, Role::TaxAdvisor | Role::Betriebspruefer);
    let has_pos = f.has_mod("hospitality-pos");
    let has_team = f.has_mod("team-hr-de");
    let has_banquet = f.has_mod("banquet-events");
    let has_inbox = f.has_mod("inbox-crm");

    let mut rows = Vec::new();
    if !tax_only && has_banquet {
        for (title, venue, guests) in f.upcoming_bookings.iter().take(10) {
            rows.push(format!("[\"{}\", \"{}\", \"{guests} guests\"]", esc_lang(title), esc_lang(venue)));
        }
    }
    if rows.is_empty() {
        for (name, folder, date) in f.recent_docs.iter().take(10) {
            rows.push(format!("[\"{}\", \"{}\", \"{}\"]", esc_lang(name), esc_lang(folder), esc_lang(date)));
        }
    }
    if rows.is_empty() {
        rows.push("[\"Ready for your first record\", \"Upload a document or post a journal move\", \"Live\"]".to_owned());
    }
    let rows_lit = rows.join(", ");
    let table_title = if !tax_only && has_banquet && !f.upcoming_bookings.is_empty() { "Upcoming Events & Bookings" } else { "Latest Archived Documents" };
    let col3 = if !tax_only && has_banquet && !f.upcoming_bookings.is_empty() { "Party Size" } else { "Date" };

    let mut bar_parts = vec![format!("[\"Documents\", {}, \"{}\"]", f.docs_count.max(1), f.docs_count)];
    if !tax_only && has_inbox {
        bar_parts.push(format!("[\"Inbox\", {}, \"{}\"]", f.inbox_count, f.inbox_count));
        bar_parts.push(format!("[\"Contacts\", {}, \"{}\"]", f.contacts_count, f.contacts_count));
    }
    if !tax_only && has_banquet {
        bar_parts.push(format!("[\"Bookings\", {}, \"{}\"]", f.bookings_count, f.bookings_count));
    }
    bar_parts.push(format!("[\"Modules\", {}, \"{}\"]", f.enabled_modules.len().max(1), f.enabled_modules.len()));
    let bar_items = format!("[{}]", bar_parts.join(", "));

    let has_ops_pulse = !tax_only && (has_pos || has_team);
    let root_children = if has_ops_pulse { "[hero, live, grid, chart, tbl, actions]" } else { "[hero, grid, chart, tbl, actions]" };
    let live_def = if !tax_only && has_pos {
        "live = LiveMetricStrip(\"Live Floor & Labor Pulse\", [\"pos\", \"kds\", \"accounting\", \"team\"])\n"
    } else if !tax_only && has_team {
        "live = LiveMetricStrip(\"Live Operations & Team Pulse\", [\"accounting\", \"team\"])\n"
    } else {
        ""
    };

    let mut btns = Vec::new();
    if !tax_only && has_banquet { btns.push("Event Quote Calculator|prompt:Build an event pricing calculator".to_owned()); }
    if !tax_only && has_pos { btns.push("Tip-Pool Splitter|prompt:Build a shift tip-pool splitter".to_owned()); }
    if !tax_only && f.has_any_ngo() { btns.push("Open NGO Workspace|navigate:ngo".to_owned()); }
    if !tax_only && f.has_mod("science-lab-ops") { btns.push("Open Science Lab|navigate:science".to_owned()); }
    btns.push("Open Accounting|navigate:accounting".to_owned());
    if !tax_only { btns.push("Guided Setup|prompt:Help me set up this workspace".to_owned()); }
    if !tax_only && has_inbox { btns.push("Open Inbox|navigate:inbox".to_owned()); }

    let m2_hint = if has_inbox {
        if f.mail_connected { "Mailbox connected" } else { "Connect Gmail / M365" }
    } else {
        "Module disabled"
    };
    let m2_tone = if has_inbox {
        if f.mail_connected { "ok" } else { "warn" }
    } else {
        "calm"
    };
    let code = format!(
        "root = Surface(\"{co} Live Workspace Pulse\", \"Real-time workspace snapshot with live SSE sync\", \"Live Data\", {root_children})\n\
         hero = HeroBanner(\"Welcome back to {co}\", \"Everything below is live from your local database. Ask me to build a tracker, view, or guided setup anytime.\", \"live\")\n\
         {live_def}\
         grid = SectionGrid([m1, m2, m3, m4])\n\
         m1 = MetricTile(\"Documents Vault\", \"{}\", \"GoBD signed archive\", \"ok\")\n\
         m2 = MetricTile(\"Inbox Messages\", \"{}\", \"{m2_hint}\", \"{m2_tone}\")\n\
         m3 = MetricTile(\"Active Modules\", \"{}\", \"Enabled in this workspace\", \"calm\")\n\
         m4 = MetricTile(\"{}\", \"{}\", \"{}\", \"calm\")\n\
         chart = BarChart(\"Workspace Activity Mix\", {bar_items})\n\
         tbl = FilterableTable(\"{table_title}\", [\"Item\", \"Area\", \"{col3}\"], [{rows_lit}])\n\
         actions = {}",
        f.docs_count,
        if tax_only || !has_inbox { 0 } else { f.inbox_count },
        f.enabled_modules.len(),
        if has_banquet { "Bookings" } else { "Contacts" },
        if tax_only { 0 } else if has_banquet { f.bookings_count } else { f.contacts_count },
        if has_banquet { "Scheduled events" } else { "Directory records" },
        format_action_strip(&btns),
    );
    (format!("{} — Workspace Pulse", f.company_name), code)
}
