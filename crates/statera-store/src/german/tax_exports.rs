//! German Tax XML / XBRL / CSV Statutory Exporters:
//! - `Anlage EÜR` ELSTER XML (`DatenArt="EUER"`)
//! - `HGB § 5b EStG` `E-Bilanz` XBRL (`de-gaap-ci`)
//! - `Summen- und Saldenliste` (`SuSa`) CSV

use std::fmt::Write as _;

use crate::german::tax_suite::{SusaRow, TaxCockpitSnapshot};

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn format_eur_dot(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Render German `Anlage EÜR` ELSTER XML (`DatenArt="EUER"`).
pub fn render_elster_euer_xml(snap: &TaxCockpitSnapshot, year: u32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
           <TransferHeader version=\"11\"><Verfahren>ElsterErklaerung</Verfahren><DatenArt>EUER</DatenArt>\
           <Vorgang>send-Auth</Vorgang><HerstellerID>STATERA-OSS</HerstellerID></TransferHeader>\n\
           <DatenTeil><Nutzdatenblock><Nutzdaten><AnlageEUER jahr=\"{year}\">\n\
             <Unternehmen>{name}</Unternehmen>\n\
             <Einnahmen19Netto>{r19}</Einnahmen19Netto>\n\
             <Einnahmen7Netto>{r7}</Einnahmen7Netto>\n\
             <EinnahmenSteuerfrei>{r0}</EinnahmenSteuerfrei>\n\
             <VereinnahmteUSt>{ust}</VereinnahmteUSt>\n\
             <Wareneinkauf>{goods}</Wareneinkauf>\n\
             <Personalkosten>{pers}</Personalkosten>\n\
             <SonstigeBetriebsausgaben>{ops}</SonstigeBetriebsausgaben>\n\
             <GezahlteVorsteuer>{vst}</GezahlteVorsteuer>\n\
             <SteuerlicherGewinn>{profit}</SteuerlicherGewinn>\n\
           </AnlageEUER></Nutzdaten></Nutzdatenblock></DatenTeil>\n\
         </Elster>\n",
        name = xml_esc(&snap.company_name),
        r19 = format_eur_dot(snap.eur.revenue_19_net_minor),
        r7 = format_eur_dot(snap.eur.revenue_7_net_minor),
        r0 = format_eur_dot(snap.eur.revenue_taxfree_minor),
        ust = format_eur_dot(snap.eur.vat_collected_minor),
        goods = format_eur_dot(snap.eur.goods_materials_minor),
        pers = format_eur_dot(snap.eur.personnel_minor),
        ops = format_eur_dot(snap.eur.rent_operating_minor),
        vst = format_eur_dot(snap.eur.vat_paid_vorsteuer_minor),
        profit = format_eur_dot(snap.eur.profit_minor),
    )
}

/// Render HGB `§ 5b EStG` `E-Bilanz` XBRL (`de-gaap-ci` core taxonomy) instance XML.
pub fn render_hgb_ebilanz_xbrl(snap: &TaxCockpitSnapshot, year: u32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <xbrli:xbrl xmlns:xbrli=\"http://www.xbrl.org/2003/instance\" \
         xmlns:de-gaap-ci=\"http://www.xbrl.de/taxonomies/de-gaap-ci-2025-04-01\">\n\
           <xbrli:context id=\"FY{year}\"><xbrli:entity><xbrli:identifier scheme=\"http://www.elster.de\">{name}</xbrli:identifier></xbrli:entity>\
           <xbrli:period><xbrli:instant>{year}-12-31</xbrli:instant></xbrli:period></xbrli:context>\n\
           <xbrli:unit id=\"EUR\"><xbrli:measure>iso4217:EUR</xbrli:measure></xbrli:unit>\n\
           <de-gaap-ci:bs.ass.fixAss contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{fa}</de-gaap-ci:bs.ass.fixAss>\n\
           <de-gaap-ci:bs.ass.currAss.cashEquiv contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{cash}</de-gaap-ci:bs.ass.currAss.cashEquiv>\n\
           <de-gaap-ci:bs.ass contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{akt}</de-gaap-ci:bs.ass>\n\
           <de-gaap-ci:bs.eqLiab.equity contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{eq}</de-gaap-ci:bs.eqLiab.equity>\n\
           <de-gaap-ci:bs.eqLiab.liab contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{liab}</de-gaap-ci:bs.eqLiab.liab>\n\
           <de-gaap-ci:bs.eqLiab contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{pas}</de-gaap-ci:bs.eqLiab>\n\
           <de-gaap-ci:is.netIncome contextRef=\"FY{year}\" unitRef=\"EUR\" decimals=\"2\">{net}</de-gaap-ci:is.netIncome>\n\
         </xbrli:xbrl>\n",
        name = xml_esc(&snap.company_name),
        fa = format_eur_dot(snap.bilanz.fixed_assets_minor),
        cash = format_eur_dot(snap.bilanz.cash_and_bank_minor),
        akt = format_eur_dot(snap.bilanz.total_aktiva_minor),
        eq = format_eur_dot(snap.bilanz.equity_and_profit_minor),
        liab = format_eur_dot(snap.bilanz.liabilities_and_vat_minor),
        pas = format_eur_dot(snap.bilanz.total_passiva_minor),
        net = format_eur_dot(snap.eur.profit_minor),
    )
}

/// Render German `Summen- und Saldenliste` (`SuSa`) CSV.
pub fn render_susa_csv(rows: &[SusaRow]) -> String {
    let mut out = String::from("Konto;Bezeichnung;Soll_EUR;Haben_EUR;Saldo_EUR\n");
    for r in rows {
        let _ = writeln!(
            out,
            "{};\"{}\";{};{};{}",
            r.account_code,
            r.name_de.replace('"', "\"\""),
            format_eur_dot(i64::try_from(r.debit_minor).unwrap_or(0)),
            format_eur_dot(i64::try_from(r.credit_minor).unwrap_or(0)),
            format_eur_dot(r.balance_minor)
        );
    }
    out
}
