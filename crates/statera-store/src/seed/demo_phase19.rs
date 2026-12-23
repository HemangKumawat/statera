//! Phase 19 (`v0.7.0`) demo seed:
//! Granular real-world staff roles (Cleaner/Sweeper, Facility/IT Technician, Lab Tech, Temp Helper),
//! active auto-expiring temp access leases, an opt-in scoped diagnostic grant for an external outage,
//! and live facility turnaround tasks.

use crate::db::{StateraDb, StoreError, to_i64};
use crate::staff_diag_store::{
    CreateDiagnosticGrantInput, CreateFacilityTaskInput, CreateStaffLeaseInput,
    ReportExternalOutageInput,
};

pub(super) fn seed_phase19_staff_and_diagnostics(db: &mut StateraDb, company_id: u64) -> Result<(), StoreError> {
    let existing: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM staff_access_leases WHERE company_id = ?1",
            rusqlite::params![to_i64(company_id)?],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if existing > 0 {
        return Ok(());
    }

    let _ = db.create_staff_access_lease(
        company_id,
        "owner@statera.demo",
        &CreateStaffLeaseInput {
            user_email: "maria.cleaner@statera.demo".to_owned(),
            display_name: "Maria Nowak · Housekeeping & Sweeper".to_owned(),
            role: "cleaner".to_owned(),
            employment_kind: "permanent".to_owned(),
            allowed_venues: vec!["Lindenhof Gartenhaus".to_owned(), "Kaminhaus Bistro".to_owned()],
            zone_scope: "Dining Hall, Restrooms & Terrace".to_owned(),
            duration_hours: 24 * 180,
            sponsored_by_email: "manager@statera.demo".to_owned(),
            notes: "Room/table turnaround checklists & hazard reports only (zero POS/ledger/PII).".to_owned(),
        },
    )?;

    let _ = db.create_staff_access_lease(
        company_id,
        "owner@statera.demo",
        &CreateStaffLeaseInput {
            user_email: "tobias.tech@elektro-nord.de".to_owned(),
            display_name: "Tobias Krause · External IT & Facility Tech".to_owned(),
            role: "technician".to_owned(),
            employment_kind: "external_contractor".to_owned(),
            allowed_venues: vec!["Lindenhof Gartenhaus".to_owned()],
            zone_scope: "Server Rack, Wi-Fi APs & POS Printers".to_owned(),
            duration_hours: 8,
            sponsored_by_email: "owner@statera.demo".to_owned(),
            notes: "8h contractor lease for MikroTik switch & thermal printer check — auto-expires.".to_owned(),
        },
    )?;

    let _ = db.create_staff_access_lease(
        company_id,
        "owner@statera.demo",
        &CreateStaffLeaseInput {
            user_email: "samir.temp@zeitarbeit.de".to_owned(),
            display_name: "Samir Al-Mansoor · Weekend Banquet Temp".to_owned(),
            role: "temp_worker".to_owned(),
            employment_kind: "temp_agency".to_owned(),
            allowed_venues: vec!["Lindenhof Gartenhaus".to_owned()],
            zone_scope: "Banquet Hall Setup & Clearing".to_owned(),
            duration_hours: 48,
            sponsored_by_email: "manager@statera.demo".to_owned(),
            notes: "Weekend banquet agency helper — automatic lease expiry after 48h.".to_owned(),
        },
    )?;

    let _ = db.grant_diagnostic_access(
        company_id,
        "owner@statera.demo",
        &CreateDiagnosticGrantInput {
            grantee_email: "tobias.tech@elektro-nord.de".to_owned(),
            scopes: vec!["diag_network_wifi".to_owned(), "diag_pos_tse_printers".to_owned()],
            outage_reason: "External ISP fiber flap + kitchen thermal printer timeout during lunch prep".to_owned(),
            external_system: "pos_printer".to_owned(),
            duration_minutes: 240,
        },
    )?;

    let _ = db.report_external_outage(
        company_id,
        "manager@statera.demo",
        &ReportExternalOutageInput {
            system_key: "pos_printer".to_owned(),
            venue_name: "Lindenhof Gartenhaus".to_owned(),
            severity: "degraded".to_owned(),
            summary: "Epson TM-T88VI kitchen ticket printer offline on LAN; KDS tablet fallback active".to_owned(),
            fallback_mode_active: true,
            assigned_tech_email: "tobias.tech@elektro-nord.de".to_owned(),
        },
    )?;

    for (venue, zone, kind, title, role, email) in [
        ("Lindenhof Gartenhaus", "Banquet Hall A", "cleaning", "Sweep & sanitize banquet floor + reset chairs after 120p lunch", "cleaner", "maria.cleaner@statera.demo"),
        ("Lindenhof Gartenhaus", "Kitchen Pass", "outage_fix", "Inspect Epson TM-T88VI PoE/LAN drop & verify KDS fallback queue", "technician", "tobias.tech@elektro-nord.de"),
        ("Physics & Microscopy Wing", "Optics Lab 101", "safety_check", "Verify Flammables Cabinet A1 TRGS 510 seal & -80°C ULT alarm battery", "lab_technician", ""),
    ] {
        let _ = db.create_facility_task(
            company_id,
            &CreateFacilityTaskInput {
                venue_name: venue.to_owned(),
                zone_name: zone.to_owned(),
                task_kind: kind.to_owned(),
                title: title.to_owned(),
                assigned_role: role.to_owned(),
                assigned_email: email.to_owned(),
            },
        )?;
    }
    Ok(())
}
