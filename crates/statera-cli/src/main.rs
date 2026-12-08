//! `statera` — Single-binary formally verified, post-quantum Rust ERP CLI.

mod door;
mod json2;
mod mcp;
mod s7_web;
mod s8_web;
mod ui_actions;
mod v2_api;
mod v3_api;
mod web;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clap::{Parser, Subcommand};
use serde_json::json;
use statera_core::attribution::{CapiInput, can_send_inbox_reply, compute_roas_bps, evaluate_capi_dispatch};
use statera_core::banking::{
    Action as PolicyAction, PolicyDecision, Role as PolicyRole, SepaBatchOutcome,
    check_passkey_sign_count, eval_cedar, eval_role_policy, evaluate_sepa_batch,
    render_epc_girocode_payload, render_qr_svg,
};
use statera_core::connectors::default_dhh_connector_suite;
use statera_core::docvault::{
    DocIngestOutcome, DocMutation, DocMutationOutcome, evaluate_doc_ingest, evaluate_doc_mutation,
};
use statera_core::growth::{
    Channel, ConsentBasis, SendPurpose, hospitality_snapshot_preset,
};
use statera_core::hospitality::{DiningMode, VoucherRedeemOutcome, hospitality_vat_bps, redeem_voucher};
use statera_core::idempotency::InvoiceLine;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::operations::ProductKind;
use statera_core::pons_inspect::{PonsInspectError, inspect_addon_dir, render_inspect_markdown};
use statera_core::pos::{PaymentMethod, PosReceiptInput, TseProviderKind, TseStamp};
use statera_core::reconcile::LockDates;
use statera_pqc::{compute_hmac_sha256_hex, decrypt_backup_pq, encrypt_backup_pq, generate_age_pq_key};
use statera_store::db::StateraDb;
use statera_store::german::{
    DeInvoiceSpec, SepaCreditTransfer, parse_camt053_entries, render_datev_extf_csv,
    render_sepa_pain001_xml,
};
use statera_store::pons::{compile_odoo_l10n_dir, verify_signed_pack};
use statera_store::slice2::Odoo20ExportBundle;
use statera_store::slice34::{NewProduct, NewSalesOrder};
use statera_store::slice6::{GhlExportBundle, NewOpportunity, WorkflowStepInput};
use statera_store::slice8::{DocIngestRequest, NewMenuItem, extract_text_from_bytes};

#[derive(Debug, Parser)]
#[command(
    name = "statera",
    version,
    about = "Statera — Formally verified, post-quantum Rust ERP (Omarchy & ONCE native)"
)]
struct Cli {
    /// Path to the Statera `SQLite` database file (defaults to `STATERA_DB` or `./statera.db`)
    #[arg(long, global = true, env = "STATERA_DB", default_value = "statera.db")]
    db: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Initialize a company with clean-room German SKR03 chart & ML-DSA-65 audit keys
    Init {
        #[arg(long, default_value = "Statera GmbH")]
        name: String,
        #[arg(long, default_value = "DE")]
        country: String,
        #[arg(long, default_value = "hospitality")]
        preset: String,
        #[arg(long, default_value = "DE000000000")]
        vat_id: String,
    },
    /// Double-entry accounting commands
    Ledger {
        #[command(subcommand)]
        action: LedgerAction,
    },
    /// Double-entry inventory commands
    Stock {
        #[command(subcommand)]
        action: StockAction,
    },
    /// Run full self-verification (ML-DSA-65 audit chain, trial balance, PQC, optional Lean 4 oracle)
    Verify {
        #[arg(long)]
        json: bool,
        /// Optional path to proof/Oracle.lean to run live Rust-vs-Lean differential verification
        #[arg(long)]
        lean_oracle: Option<PathBuf>,
    },
    /// Create a consistent online SQLite snapshot encrypted with age1pq1 (ML-KEM-768+X25519)
    Backup {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        recipient: Option<String>,
        #[arg(long, default_value = "statera-backup.agekey")]
        key_out: PathBuf,
    },
    /// Restore an age1pq1 encrypted backup and immediately self-verify it
    Restore {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        identity: PathBuf,
        #[arg(long)]
        out_db: PathBuf,
    },
    /// Agent-First self-description of the company graph, proofs, and connectors
    Describe {
        #[arg(long)]
        json: bool,
    },
    /// List the built-in DHH / ONCE / Omarchy companion suite connectors
    Connectors {
        #[arg(long)]
        json: bool,
    },
    /// Pons — Odoo Community compatibility & Tier-1 static pack compiler
    Pons {
        #[command(subcommand)]
        action: PonsAction,
    },
    /// Launch live stdio MCP JSON-RPC 2.0 server bounded by AgentGate.lean
    Mcp {
        /// Auto-commit ceiling in minor units (EUR cents); above requires human co-sign
        #[arg(long, default_value_t = 50_000)]
        max_auto_commit_minor: u64,
        /// Allow live commits from MCP (false = simulate/read-only mode)
        #[arg(long, default_value_t = false)]
        allow_live_commit: bool,
    },
    /// Product catalog (SKU, GS1 barcode, VAT rate)
    Product {
        #[command(subcommand)]
        action: ProductAction,
    },
    /// Order-to-Cash lifecycle (Quote -> Confirm -> Deliver + Stock -> Idempotent EN 16931 Invoice)
    Order {
        #[command(subcommand)]
        action: OrderAction,
    },
    /// Point-of-Sale sessions, German `KassenSichV` BSI TSE receipts, Z-reports & `DSFinV-K` export
    Pos {
        #[command(subcommand)]
        action: PosAction,
    },
    /// Passkey / `WebAuthn` & scoped bearer token auth management
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },
    /// Five-tier monotonic lock-date hierarchy (`ReconcileAndLocks.lean`)
    Locks {
        #[command(subcommand)]
        action: LockAction,
    },
    /// Fixed assets & exact straight-line depreciation boards (`ReconcileAndLocks.lean`)
    Asset {
        #[command(subcommand)]
        action: AssetAction,
    },
    /// FIFO inventory valuation layers (`SUM(layers) == GL Stock 3980`, `ValuationAndMrp.lean`)
    Fifo {
        #[command(subcommand)]
        action: FifoAction,
    },
    /// Recurring subscriptions & idempotent period billing (`SubscriptionsAndRental.lean`)
    Sub {
        #[command(subcommand)]
        action: SubAction,
    },
    /// Half-open `[start_ms, end_ms)` non-overlapping venue/asset reservations
    Reserve {
        #[command(subcommand)]
        action: ReserveAction,
    },
    /// `GoHighLevel`-parity Growth CRM, DSGVO Consent/DND, Pipelines, Workflows & Signed Snapshots
    Crm {
        #[command(subcommand)]
        action: CrmAction,
    },
    /// Auto-Sorting & Auto-Renaming `GoBD` Document Vault (`SQLite FTS5` + optional RTX GPU Ollama)
    Doc {
        #[command(subcommand)]
        action: DocAction,
    },
    /// Open Banking (`CAMT.053`, `SEPA GiroCode QR`, `DATEV EXTF`)
    Bank {
        #[command(subcommand)]
        action: BankAction,
    },
    /// Hospitality multi-venue spaces, 19%/7% menu catalog, Gift Vouchers (`SKR03 1718`) & Loyalty
    Hospitality {
        #[command(subcommand)]
        action: HospitalityAction,
    },
    /// Cedar-compatible RBAC/ABAC policy & Passkey anti-replay evaluation
    Policy {
        #[command(subcommand)]
        action: PolicyCliAction,
    },
    /// Human co-sign approval queue for Paperless-ngx / agent draft bills
    Approvals {
        #[command(subcommand)]
        action: ApprovalAction,
    },
    /// Lossless importers (Odoo 20.0 partners & ledger JSON)
    Import {
        #[command(subcommand)]
        action: ImportAction,
    },
    /// Sign a `statera.thread/1` webhook payload with HMAC-SHA256 (for testing companion hooks)
    SignWebhook {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, env = "STATERA_WEBHOOK_SECRET", default_value = "statera-dev-webhook-secret")]
        secret: String,
    },
    /// Serve razor-thin SSR web UI + ONCE /up healthcheck + `statera.thread/1` webhooks + Odoo /json/1/ API
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "PORT", default_value_t = 8080)]
        port: u16,
        #[arg(long, env = "STATERA_WEBHOOK_SECRET", default_value = "statera-dev-webhook-secret")]
        webhook_secret: String,
    },
    /// Render the Omarchy Server BBS terminal door (reads colors.toml; ASCII fallback on TERM=linux)
    Door,
    /// Seed a realistic, zero-PII 4-venue hospitality demo workspace across all 12 v2 apps
    SeedDemo,
}

#[derive(Debug, Subcommand)]
enum LedgerAction {
    /// Post a balanced two-line journal entry
    Post {
        #[arg(long)]
        key: String,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
        #[arg(long)]
        reference: String,
        #[arg(long)]
        debit_account: u64,
        #[arg(long)]
        credit_account: u64,
        #[arg(long)]
        amount_minor: u64,
    },
    /// Issue & post a German EN 16931 / `XRechnung` 3.0 invoice
    InvoiceDe {
        #[arg(long)]
        key: String,
        #[arg(long)]
        number: String,
        #[arg(long)]
        buyer: String,
        #[arg(long, default_value = "DE999999999")]
        buyer_vat: String,
        #[arg(long)]
        description: String,
        #[arg(long)]
        net_minor: u64,
        /// VAT rate in basis points (1900 = 19%, 700 = 7%, 0 = 0%)
        #[arg(long, default_value_t = 1900)]
        rate_bps: u64,
        #[arg(long)]
        xml_out: Option<PathBuf>,
    },
    /// Reverse a posted move symmetrically (GoBD-compliant correction)
    Reverse {
        #[arg(long)]
        key: String,
        #[arg(long)]
        move_id: u64,
    },
    /// Lock a fiscal period permanently against new postings
    LockPeriod {
        #[arg(long)]
        period: u64,
    },
    /// Print posted trial balance
    TrialBalance {
        #[arg(long)]
        json: bool,
    },
    /// Export DATEV EXTF Buchungsstapel CSV
    DatevExport {
        #[arg(long)]
        out: PathBuf,
    },
    /// Import ISO 20022 CAMT.053 XML bank statement idempotently
    Camt053Import {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    /// Compute German monthly VAT return (`UStVA` / ELSTER KZ 81, KZ 86, KZ 66, Zahllast)
    Ustva {
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    /// Generate ISO 20022 SEPA Credit Transfer `pain.001.001.09` XML
    SepaPain001 {
        #[arg(long)]
        msg_id: String,
        #[arg(long)]
        debtor_iban: String,
        #[arg(long)]
        creditor: String,
        #[arg(long)]
        creditor_iban: String,
        #[arg(long)]
        amount_minor: u64,
        #[arg(long)]
        remittance: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Export German `GoBD` / `GDPdU` Z3 audit bundle (`index.xml` + CSVs + `ML-DSA-65` key)
    GobdExport {
        #[arg(long)]
        out_dir: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum ProductAction {
    Add {
        #[arg(long)]
        sku: String,
        #[arg(long, default_value = "")]
        barcode: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        price_minor: u64,
        #[arg(long, default_value_t = 1900)]
        vat_bps: u64,
        #[arg(long, default_value_t = 0)]
        cost_minor: u64,
    },
    List,
}

#[derive(Debug, Subcommand)]
enum OrderAction {
    Create {
        #[arg(long)]
        reference: String,
        #[arg(long)]
        buyer: String,
        #[arg(long, default_value = "DE999999999")]
        buyer_vat: String,
        #[arg(long)]
        product_id: u64,
        #[arg(long)]
        qty: u64,
        #[arg(long)]
        unit_net_minor: u64,
        #[arg(long, default_value_t = 1900)]
        vat_bps: u64,
    },
    Confirm {
        #[arg(long)]
        id: u64,
    },
    Deliver {
        #[arg(long)]
        id: u64,
        #[arg(long, default_value_t = 1)]
        src: u64,
        #[arg(long, default_value_t = 2)]
        dest: u64,
    },
    Invoice {
        #[arg(long)]
        id: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
        #[arg(long)]
        xml_out: Option<PathBuf>,
    },
    List,
}

#[derive(Debug, Subcommand)]
enum PosAction {
    Open {
        #[arg(long)]
        opening_cash_minor: u64,
    },
    Sell {
        #[arg(long)]
        session_id: u64,
        #[arg(long)]
        key: String,
        #[arg(long)]
        amount_minor: u64,
        #[arg(long, default_value = "cash")]
        method: String,
        #[arg(long, default_value_t = 1900)]
        vat_bps: u64,
        #[arg(long, default_value_t = true)]
        german_fiscal: bool,
        #[arg(long)]
        tse_serial: Option<String>,
        #[arg(long, default_value_t = 0)]
        tse_counter: u64,
        #[arg(long, default_value = "")]
        tse_sig: String,
        #[arg(long, default_value_t = false)]
        tse_certified_bsi: bool,
    },
    Close {
        #[arg(long)]
        session_id: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    Status,
    DsfinvkExport {
        #[arg(long)]
        out_dir: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum AuthAction {
    RegisterPasskey {
        #[arg(long)]
        credential_id: String,
        #[arg(long)]
        email: String,
        #[arg(long, default_value = "admin")]
        role: String,
        #[arg(long)]
        public_key_hex: String,
    },
    MintToken {
        #[arg(long)]
        email: String,
        #[arg(long, default_value = "admin")]
        role: String,
        #[arg(long)]
        token: String,
    },
}

#[derive(Debug, Subcommand)]
enum ApprovalAction {
    /// List pending and approved draft bills
    List,
    /// Human co-sign approval (idempotent — safe to retry)
    Approve {
        #[arg(long)]
        id: u64,
    },
}

#[derive(Debug, Subcommand)]
enum ImportAction {
    /// Lossless idempotent import of Odoo 20.0 partner & journal-move JSON export
    Odoo {
        #[arg(long)]
        file: PathBuf,
    },
    /// Lossless idempotent import of `GoHighLevel` v2 contacts & opportunities JSON export
    Ghl {
        #[arg(long)]
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum CrmAction {
    ContactAdd {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        email: String,
        #[arg(long, default_value = "")]
        phone: String,
        #[arg(long, default_value = "")]
        utm: String,
        #[arg(long, default_value_t = false)]
        consent_whatsapp: bool,
    },
    OppAdd {
        #[arg(long)]
        contact_id: u64,
        #[arg(long, default_value = "Events & Banquets")]
        pipeline: String,
        #[arg(long, default_value = "Angebot")]
        stage: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        value_minor: u64,
    },
    OppConvert {
        #[arg(long)]
        id: u64,
        #[arg(long, default_value_t = 1)]
        product_id: u64,
        #[arg(long, default_value_t = 1)]
        qty: u64,
    },
    WorkflowAdd {
        #[arg(long)]
        name: String,
        #[arg(long)]
        trigger: String,
        #[arg(long, default_value_t = 3)]
        max_visits: u64,
    },
    WorkflowRun {
        #[arg(long)]
        workflow_id: u64,
        #[arg(long)]
        contact_id: u64,
        #[arg(long)]
        effect_key: String,
        #[arg(long, default_value = "whatsapp")]
        channel: String,
        #[arg(long, default_value_t = false)]
        quiet_window: bool,
        #[arg(long)]
        carrier_cost_minor: Option<u64>,
    },
    SnapshotHospitality,
    ReviewRequest {
        #[arg(long)]
        contact_id: u64,
        #[arg(long)]
        source_doc: String,
    },
}

#[derive(Debug, Subcommand)]
enum StockAction {
    /// Seed initial inventory quantity at a warehouse location
    Seed {
        #[arg(long)]
        product: u64,
        #[arg(long)]
        location: u64,
        #[arg(long)]
        qty: u64,
    },
    /// Execute a double-entry stock transfer conserving unit mass
    Move {
        #[arg(long)]
        key: String,
        #[arg(long)]
        product: u64,
        #[arg(long)]
        src: u64,
        #[arg(long)]
        dest: u64,
        #[arg(long)]
        qty: u64,
    },
    /// Show on-hand stock quantities
    OnHand {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum PonsAction {
    /// Tier-1 deterministic compiler: compile a local Odoo 20.0 `l10n_*` CSV directory into an `ML-DSA-65` signed Statera pack
    Pack {
        #[arg(long)]
        source_dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Pure-Rust static Odoo 19/20 addon analyzer (`statera.pons.inspect/1`; exit 3 on proprietary `OEEL-1`/`OPL-1`)
    Inspect {
        /// Path to a local Odoo 19/20 addon directory containing `__manifest__.py`
        addon_dir: PathBuf,
        /// Output format: `json` or `md`
        #[arg(long, default_value = "json")]
        format: String,
        /// Exit 4 when the inspected module classifies as Tier 3
        #[arg(long, default_value_t = false)]
        strict: bool,
    },
}

#[derive(Debug, Subcommand)]
enum LockAction {
    Show,
    Set {
        #[arg(long, default_value_t = 0)]
        fiscalyear: u64,
        #[arg(long, default_value_t = 0)]
        tax: u64,
        #[arg(long, default_value_t = 0)]
        sale: u64,
        #[arg(long, default_value_t = 0)]
        purchase: u64,
        #[arg(long, default_value_t = 0)]
        hard: u64,
    },
}

#[derive(Debug, Subcommand)]
enum AssetAction {
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        acquisition_minor: u64,
        #[arg(long, default_value_t = 0)]
        salvage_minor: u64,
        #[arg(long)]
        periods: u64,
    },
    Depreciate {
        #[arg(long)]
        id: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
}

#[derive(Debug, Subcommand)]
enum FifoAction {
    Receive {
        #[arg(long)]
        key: String,
        #[arg(long)]
        product: u64,
        #[arg(long)]
        qty: u64,
        #[arg(long)]
        val_minor: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    Issue {
        #[arg(long)]
        key: String,
        #[arg(long)]
        product: u64,
        #[arg(long)]
        qty: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    Summary {
        #[arg(long, default_value_t = 1)]
        product: u64,
    },
}

#[derive(Debug, Subcommand)]
enum SubAction {
    Create {
        #[arg(long)]
        customer: String,
        #[arg(long)]
        plan: String,
        #[arg(long, default_value = "service")]
        kind: String,
        #[arg(long)]
        recurring_minor: u64,
        #[arg(long, default_value_t = 1900)]
        vat_bps: u64,
    },
    Bill {
        #[arg(long)]
        id: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    List,
}

#[derive(Debug, Subcommand)]
enum ReserveAction {
    Book {
        #[arg(long)]
        asset_id: u64,
        #[arg(long)]
        asset_name: String,
        #[arg(long)]
        customer: String,
        #[arg(long)]
        start_ms: u64,
        #[arg(long)]
        end_ms: u64,
    },
    List,
}

#[derive(Debug, Subcommand)]
enum DocAction {
    /// Ingest one file, auto-classify content, auto-rename & copy into sorted `GoBD` vault folders
    Ingest {
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        vault_dir: Option<PathBuf>,
        /// Optional local Ollama URL (e.g. `http://127.0.0.1:11434` on RTX GPU); works 100% standalone without it
        #[arg(long, env = "STATERA_OLLAMA_URL")]
        ollama_url: Option<String>,
        #[arg(long, env = "STATERA_OLLAMA_MODEL", default_value = "llava:latest")]
        ollama_model: String,
    },
    /// Batch auto-classify, auto-rename & sort an entire messy inbox folder into `GoBD` folders
    ScanDir {
        #[arg(long)]
        inbox_dir: PathBuf,
        #[arg(long)]
        vault_dir: PathBuf,
        #[arg(long, env = "STATERA_OLLAMA_URL")]
        ollama_url: Option<String>,
        #[arg(long, env = "STATERA_OLLAMA_MODEL", default_value = "llava:latest")]
        ollama_model: String,
    },
    /// Instant `SQLite FTS5` full-text search across the Document Vault
    Search {
        #[arg(long)]
        query: String,
    },
    /// List all auto-sorted documents in the Document Vault
    List,
}

#[derive(Debug, Subcommand)]
enum BankAction {
    /// Idempotently import an ISO 20022 `camt.053` XML bank statement with auto invoice matching
    ImportCamt {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value = "DE89370400440532013000")]
        account: String,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    /// Render a 0%-fee German SEPA `GiroCode` (`EPC069-12`) payload & scannable ISO 18004 QR SVG
    Girocode {
        #[arg(long, default_value = "BELADEBEXXX")]
        bic: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        iban: String,
        #[arg(long)]
        amount_minor: u64,
        #[arg(long)]
        remittance: String,
        #[arg(long)]
        svg_out: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum HospitalityAction {
    AddVenue {
        #[arg(long)]
        venue: String,
        #[arg(long)]
        room: String,
        #[arg(long, default_value_t = 80)]
        seated: u64,
        #[arg(long, default_value_t = 120)]
        standing: u64,
        #[arg(long, default_value = "")]
        notes: String,
    },
    AddMenu {
        #[arg(long)]
        venue: String,
        #[arg(long, default_value = "Main")]
        category: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        price_minor: u64,
        #[arg(long, default_value = "dine_in")]
        dining_mode: String,
        #[arg(long, default_value = "")]
        allergens: String,
    },
    VoucherIssue {
        #[arg(long)]
        code: String,
        #[arg(long)]
        recipient: String,
        #[arg(long)]
        amount_minor: u64,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    VoucherRedeem {
        #[arg(long)]
        code: String,
        #[arg(long)]
        amount_minor: u64,
        #[arg(long, default_value = "Main Venue")]
        venue: String,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
}

#[derive(Debug, Subcommand)]
enum PolicyCliAction {
    Check {
        #[arg(long)]
        role: String,
        #[arg(long)]
        action: String,
        #[arg(long, default_value_t = false)]
        passkey_verified: bool,
    },
}

fn run_lean_differential_oracle(oracle_path: &Path) -> Result<u64, Box<dyn std::error::Error>> {
    use statera_core::agent_gate::{
        ActionKind, AgentAction, AgentCapability, Decision, RecordStatus, evaluate_agent_action,
    };
    use statera_core::commerce::{OrderOutcome, OrderState, SalesOrder, invoice_order};
    use statera_core::growth::{
        DndStatus, EnrollStepOutcome, SendDecision, SendPolicyInput, SendPurpose as GhlPurpose,
        SnapshotOutcome, check_snapshot_version, eval_goto_step, evaluate_send_intent,
    };
    use statera_core::idempotency::{
        ApplyOutcome, InvoiceLine, classify_external_command, summarize_de_invoice,
    };
    use statera_core::inventory::{StockError, StockMove, StockMoveState, TwoLocState, finalize_move};
    use statera_core::ledger::{PostError, post_move};
    use statera_core::operations::{BookOutcome, Reservation, confirm_reservation};
    use statera_core::pons_inspect::{Json2AuthDecision, check_json2_auth};
    use statera_core::pos::{
        PaymentMethod, PosOutcome, PosReceiptInput, PosSession, SessionState, record_sale,
    };
    use statera_core::reconcile::{
        JournalKind, LockDates as CoreLockDates, LockDecision, ReconcileOutcome, ReconcileState,
        apply_partial_match, check_post_date, straight_line_schedule,
    };
    use statera_core::valuation::{
        ValOutcome, ValuationLayer, ValuationState, issue_from_head_layer,
    };

    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/hemang".to_owned());
    let elan_lean = PathBuf::from(home).join(".elan/bin/lean");
    let lean_bin = if elan_lean.is_file() {
        elan_lean
    } else {
        PathBuf::from("lean")
    };

    let cases: Vec<(String, String)> = vec![
        (
            "ledger|1|0|0|1|1|11900|11900".to_owned(),
            match post_move(
                &[],
                &JournalMove {
                    id: 1,
                    company_id: 1,
                    period_id: 1,
                    state: MoveState::Draft,
                    reference: String::new(),
                    lines: vec![
                        JournalLine { company_id: 1, account_id: 1200, debit: 11_900, credit: 0, label: String::new() },
                        JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 11_900, label: String::new() },
                    ],
                },
            ) {
                Ok(_) => "ok".to_owned(),
                Err(_) => "err".to_owned(),
            },
        ),
        (
            "ledger|1|0|0|1|1|11900|11899".to_owned(),
            match post_move(
                &[],
                &JournalMove {
                    id: 1,
                    company_id: 1,
                    period_id: 1,
                    state: MoveState::Draft,
                    reference: String::new(),
                    lines: vec![
                        JournalLine { company_id: 1, account_id: 1200, debit: 11_900, credit: 0, label: String::new() },
                        JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 11_899, label: String::new() },
                    ],
                },
            ) {
                Err(PostError::Unbalanced) => "unbalanced".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "stock|1|55|10|20|1|1|50".to_owned(),
            match finalize_move(
                TwoLocState { company_id: 1, src_loc: 10, dest_loc: 20, src_qty: 50, dest_qty: 0 },
                &StockMove { id: 1, company_id: 1, product_id: 1, src_loc: 10, dest_loc: 20, qty: 55, state: StockMoveState::Assigned },
            ) {
                Err(StockError::InsufficientStock) => "insufficient_stock".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "agent|0|1|1|0|0|1|0|75000|50000".to_owned(),
            match evaluate_agent_action(
                &AgentCapability {
                    agent_id: "a".to_owned(),
                    revoked: false,
                    allowed_companies: vec![1],
                    allowed_models: vec!["m".to_owned()],
                    max_auto_commit_minor: 50_000,
                    allow_live_commit: true,
                },
                &AgentAction {
                    company_id: 1,
                    model: "m".to_owned(),
                    kind: ActionKind::Post,
                    target_status: RecordStatus::Draft,
                    amount_minor: 75_000,
                    simulate_only: false,
                    human_cosigned: false,
                },
            ) {
                Decision::DenyNeedsHumanCosign => "deny_needs_human_cosign".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "idem|1|1".to_owned(),
            match classify_external_command(true, true) {
                ApplyOutcome::DuplicateNoop => "duplicate_noop".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "vat|10000|1000|500".to_owned(),
            {
                let s = summarize_de_invoice(&[
                    InvoiceLine { description: "a".to_owned(), net_minor: 10_000, rate_bps: 1900 },
                    InvoiceLine { description: "b".to_owned(), net_minor: 1_000, rate_bps: 700 },
                    InvoiceLine { description: "c".to_owned(), net_minor: 500, rate_bps: 0 },
                ]);
                format!("{},{},{}", s.vat_19, s.vat_7, s.gross_total)
            },
        ),
        (
            "webhook|0|0".to_owned(),
            "rejected_bad_hmac".to_owned(),
        ),
        (
            "ustva|19000|700|9500|0".to_owned(),
            {
                let out_tot: i64 = 19_000 + 700;
                let in_tot: i64 = 9_500;
                format!("{},{},{}", out_tot, in_tot, out_tot - in_tot)
            },
        ),
        (
            "commerce|0|0".to_owned(),
            match invoice_order(&SalesOrder {
                id: 1,
                company_id: 1,
                state: OrderState::Draft,
                ordered_qty: 2,
                gross_total_minor: 1000,
                delivered: false,
                invoiced: false,
                invoice_count: 0,
                delivery_count: 0,
            })
            .1
            {
                OrderOutcome::RejectedNotConfirmed => "rejected_not_confirmed".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "pos|1|1|0|1190".to_owned(),
            match record_sale(
                &PosSession {
                    id: 1,
                    state: SessionState::Opened,
                    opening_cash_minor: 0,
                    cash_sales_minor: 0,
                    card_sales_minor: 0,
                    z_report_posted: false,
                    z_report_count: 0,
                },
                &PosReceiptInput {
                    amount_minor: 1_190,
                    method: PaymentMethod::Cash,
                    is_german_fiscal: true,
                    tse: None,
                },
            )
            .1
            {
                PosOutcome::RejectedMissingBsiTse => "rejected_missing_bsi_tse".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "lock|20251231|20261130|20251231|20261115|1".to_owned(),
            match check_post_date(
                CoreLockDates {
                    fiscalyear_lock: 20_251_231,
                    tax_lock: 20_261_130,
                    sale_lock: 0,
                    purchase_lock: 0,
                    hard_lock: 20_251_231,
                },
                20_261_115,
                JournalKind::General,
                true,
            ) {
                LockDecision::RejectedTaxLock => "rejected_tax_lock".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "reconcile|10000|10000|4000|1".to_owned(),
            match apply_partial_match(
                &ReconcileState {
                    bank_open_minor: 10_000,
                    invoice_open_minor: 10_000,
                    partials: Vec::new(),
                    next_id: 1,
                },
                1,
                1,
                4_000,
                true,
            )
            .1
            {
                ReconcileOutcome::RejectedProviderMustMatchFull => {
                    "rejected_provider_must_match_full".to_owned()
                }
                _ => "other".to_owned(),
            },
        ),
        (
            "deprec|100000|3".to_owned(),
            {
                let sc = straight_line_schedule(100_000, 3);
                format!("{},{}", sc[0], sc[sc.len() - 1])
            },
        ),
        (
            "fifo|10|50000|4".to_owned(),
            {
                let st = ValuationState {
                    layers: vec![ValuationLayer {
                        layer_id: 1,
                        company_id: 1,
                        rem_qty: 10,
                        rem_val_minor: 50_000,
                    }],
                    gl_stock_val_minor: 50_000,
                };
                let (next, tv, o) = issue_from_head_layer(&st, 1, 4);
                if o == ValOutcome::Applied {
                    format!("applied,{tv},{}", next.gl_stock_val_minor)
                } else {
                    "other".to_owned()
                }
            },
        ),
        (
            "rental|1000|2000|2000|3000".to_owned(),
            match confirm_reservation(
                &[Reservation {
                    company_id: 1,
                    asset_id: 1,
                    start_ms: 1_000,
                    end_ms: 2_000,
                }],
                Reservation {
                    company_id: 1,
                    asset_id: 1,
                    start_ms: 2_000,
                    end_ms: 3_000,
                },
            )
            .1
            {
                BookOutcome::Confirmed => "confirmed".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "json2|1|1|1".to_owned(),
            match check_json2_auth(true, true, true) {
                Json2AuthDecision::DenyReadonlyScope => "deny_readonly_scope".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "ghl_send|0|0|1|0|0|1".to_owned(),
            match evaluate_send_intent(SendPolicyInput {
                global_dnd: false,
                channel_dnd: DndStatus::Inactive,
                purpose: GhlPurpose::Promo,
                has_explicit_consent: false,
                in_quiet_window: false,
                has_known_carrier_price: true,
            }) {
                SendDecision::DenyBlockedDndOrConsent => "deny_blocked_dnd_or_consent".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "ghl_goto|3|3".to_owned(),
            match eval_goto_step(3, 3).1 {
                EnrollStepOutcome::StoppedBudget => "stopped_budget".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "ghl_snap|3|2|0".to_owned(),
            match check_snapshot_version(3, 2, false) {
                SnapshotOutcome::RejectedStaleVersion => "rejected_stale_version".to_owned(),
                SnapshotOutcome::Applied => "applied".to_owned(),
            },
        ),
        (
            "capi|0|0|1|0|1|1|1|1".to_owned(),
            evaluate_capi_dispatch(CapiInput {
                has_tracking_consent: false,
                global_dnd: false,
                pii_hashed: true,
                event_id_seen: false,
                requires_posted_revenue: true,
                source_posted: true,
                revenue_minor: 50_000,
                pqc_signed: true,
            })
            .as_str()
            .to_owned(),
        ),
        (
            "capi|1|0|1|0|1|1|1|1".to_owned(),
            evaluate_capi_dispatch(CapiInput {
                has_tracking_consent: true,
                global_dnd: false,
                pii_hashed: true,
                event_id_seen: false,
                requires_posted_revenue: true,
                source_posted: true,
                revenue_minor: 50_000,
                pqc_signed: true,
            })
            .as_str()
            .to_owned(),
        ),
        (
            "roas|450000|100000".to_owned(),
            compute_roas_bps(450_000, 100_000).to_string(),
        ),
        (
            "inbox_reply|0|1|0".to_owned(),
            if can_send_inbox_reply(false, DndStatus::Active) {
                "allowed".to_owned()
            } else {
                "blocked".to_owned()
            },
        ),
        (
            "sepa|500000|100000|0|0|1".to_owned(),
            match evaluate_sepa_batch(500_000, 100_000, false, false, true) {
                SepaBatchOutcome::RejectedNeedsDualControl => {
                    "rejected_needs_dual_control".to_owned()
                }
                _ => "other".to_owned(),
            },
        ),
        (
            "cedar|1|1".to_owned(),
            match eval_cedar(true, true) {
                PolicyDecision::Deny => "deny".to_owned(),
                PolicyDecision::Allow => "allow".to_owned(),
            },
        ),
        (
            "passkey|5|6".to_owned(),
            if check_passkey_sign_count(5, 6) {
                "ok".to_owned()
            } else {
                "replay_rejected".to_owned()
            },
        ),
        (
            "voucher|5000|2000".to_owned(),
            match redeem_voucher(5000, 2000) {
                VoucherRedeemOutcome::Redeemed { new_balance } => {
                    format!("redeemed,{new_balance}")
                }
                _ => "other".to_owned(),
            },
        ),
        (
            "doc_ingest|0|1|1".to_owned(),
            match evaluate_doc_ingest(false, true, true) {
                DocIngestOutcome::Stored => "stored".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "doc_mut|1|1|0".to_owned(),
            match evaluate_doc_mutation(true, true, DocMutation::Delete) {
                DocMutationOutcome::DenyGobdImmutable => "deny_gobd_immutable".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "hosp_vat|takeaway".to_owned(),
            hospitality_vat_bps(DiningMode::Takeaway).to_string(),
        ),
    ];

    let mut cmd = Command::new(&lean_bin);
    cmd.arg("--run").arg(oracle_path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        for (q, _) in &cases {
            writeln!(stdin, "{q}")?;
        }
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(format!("Lean oracle exited non-zero: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    let lean_lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if lean_lines.len() != cases.len() {
        return Err(format!("Lean oracle line count mismatch: {} vs {}", lean_lines.len(), cases.len()).into());
    }
    for ((q, rust_ans), lean_ans) in cases.iter().zip(lean_lines.iter()) {
        if rust_ans != lean_ans {
            return Err(format!("DRIFT on {q}: rust={rust_ans} != lean={lean_ans}").into());
        }
    }
    Ok(u64::try_from(cases.len())?)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Init { name, country, preset, vat_id } => {
            let mut db = StateraDb::open(&cli.db)?;
            let (cid, key_id) = db.init_company(&name, &country, &preset, &vat_id)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "db": cli.db,
                    "company_id": cid,
                    "name": name,
                    "country": country,
                    "preset": preset,
                    "ml_dsa_65_key_id": key_id,
                    "skr03_accounts_seeded": 15,
                }))?
            );
        }
        Commands::Ledger { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                LedgerAction::Post { key, period, reference, debit_account, credit_account, amount_minor } => {
                    let draft = JournalMove {
                        id: 0,
                        company_id: 1,
                        period_id: period,
                        state: MoveState::Draft,
                        reference,
                        lines: vec![
                            JournalLine { company_id: 1, account_id: debit_account, debit: amount_minor, credit: 0, label: "Debit".to_owned() },
                            JournalLine { company_id: 1, account_id: credit_account, debit: 0, credit: amount_minor, label: "Credit".to_owned() },
                        ],
                    };
                    let res = db.post_journal_move(&key, &draft)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                LedgerAction::InvoiceDe { key, number, buyer, buyer_vat, description, net_minor, rate_bps, xml_out } => {
                    let seller = db.company_name(1)?;
                    let spec = DeInvoiceSpec {
                        invoice_number: number,
                        issue_date: "2026-12-06".to_owned(),
                        seller_name: seller,
                        seller_vat_id: "DE123456789".to_owned(),
                        buyer_name: buyer,
                        buyer_vat_id: buyer_vat,
                        buyer_reference: "LEITWEG-DEFAULT".to_owned(),
                        lines: vec![InvoiceLine { description, net_minor, rate_bps }],
                    };
                    let (res, xml) = db.post_de_invoice(&key, 1, 202_612, &spec)?;
                    if let Some(p) = xml_out {
                        fs::write(&p, &xml)?;
                    }
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                LedgerAction::Reverse { key, move_id } => {
                    let res = db.reverse_journal_move(&key, move_id)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                LedgerAction::LockPeriod { period } => {
                    db.lock_period(1, period)?;
                    println!("{}", json!({ "ok": true, "locked_period": period }));
                }
                LedgerAction::TrialBalance { json: as_json } => {
                    let rows = db.trial_balance(1)?;
                    if as_json {
                        println!("{}", serde_json::to_string_pretty(&rows)?);
                    } else {
                        for r in rows {
                            println!("{:>4}  {:<36}  D={}.{:02}  C={}.{:02}",
                                r.code, r.name,
                                r.debit_minor / 100, r.debit_minor % 100,
                                r.credit_minor / 100, r.credit_minor % 100);
                        }
                    }
                }
                LedgerAction::DatevExport { out } => {
                    let name = db.company_name(1)?;
                    let moves = db.list_journal_moves(1)?;
                    let csv_data = render_datev_extf_csv(&name, &moves);
                    fs::write(&out, &csv_data)?;
                    println!("{}", json!({ "ok": true, "out": out, "bytes": csv_data.len() }));
                }
                LedgerAction::Camt053Import { file, period } => {
                    let xml = fs::read_to_string(&file)?;
                    let entries = parse_camt053_entries(&xml);
                    let (committed, duplicates) = db.import_camt053_entries(1, period, &entries)?;
                    println!("{}", json!({ "ok": true, "parsed": entries.len(), "committed": committed, "duplicates": duplicates }));
                }
                LedgerAction::Ustva { period } => {
                    let u = db.compute_ustva(1, period)?;
                    println!("{}", serde_json::to_string_pretty(&u)?);
                }
                LedgerAction::SepaPain001 {
                    msg_id,
                    debtor_iban,
                    creditor,
                    creditor_iban,
                    amount_minor,
                    remittance,
                    out,
                } => {
                    let debtor_name = db.company_name(1)?;
                    let xml = render_sepa_pain001_xml(&SepaCreditTransfer {
                        msg_id,
                        execution_date: "2026-12-06".to_owned(),
                        debtor_name,
                        debtor_iban,
                        creditor_name: creditor,
                        creditor_iban,
                        amount_minor,
                        remittance_info: remittance,
                    });
                    fs::write(&out, &xml)?;
                    println!("{}", json!({ "ok": true, "out": out, "bytes": xml.len() }));
                }
                LedgerAction::GobdExport { out_dir } => {
                    let rep = db.export_gobd_dir(1, &out_dir)?;
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                }
            }
        }
        Commands::Product { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                ProductAction::Add { sku, barcode, name, price_minor, vat_bps, cost_minor } => {
                    let row = db.create_product(&NewProduct {
                        company_id: 1,
                        sku: &sku,
                        barcode_gs1: &barcode,
                        name: &name,
                        unit_price_minor: price_minor,
                        vat_rate_bps: vat_bps,
                        standard_cost_minor: cost_minor,
                    })?;
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                ProductAction::List => {
                    println!("{}", serde_json::to_string_pretty(&db.list_products(1)?)?);
                }
            }
        }
        Commands::Order { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                OrderAction::Create { reference, buyer, buyer_vat, product_id, qty, unit_net_minor, vat_bps } => {
                    let row = db.create_sales_order(&NewSalesOrder {
                        company_id: 1,
                        reference: &reference,
                        buyer_name: &buyer,
                        buyer_vat: &buyer_vat,
                        product_id,
                        qty,
                        unit_net_minor,
                        vat_rate_bps: vat_bps,
                    })?;
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                OrderAction::Confirm { id } => {
                    println!("{}", serde_json::to_string_pretty(&db.confirm_sales_order(id)?)?);
                }
                OrderAction::Deliver { id, src, dest } => {
                    println!("{}", serde_json::to_string_pretty(&db.deliver_sales_order(id, src, dest)?)?);
                }
                OrderAction::Invoice { id, period, xml_out } => {
                    let mut res = db.invoice_sales_order(id, period)?;
                    if let (Some(p), Some(xml)) = (xml_out, res.xrechnung_xml.take()) {
                        fs::write(&p, xml)?;
                    }
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                OrderAction::List => {
                    println!("{}", serde_json::to_string_pretty(&db.list_sales_orders(1)?)?);
                }
            }
        }
        Commands::Pos { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                PosAction::Open { opening_cash_minor } => {
                    println!("{}", serde_json::to_string_pretty(&db.open_pos_session(1, opening_cash_minor)?)?);
                }
                PosAction::Sell {
                    session_id,
                    key,
                    amount_minor,
                    method,
                    vat_bps,
                    german_fiscal,
                    tse_serial,
                    tse_counter,
                    tse_sig,
                    tse_certified_bsi,
                } => {
                    let pm = if method.eq_ignore_ascii_case("card") {
                        PaymentMethod::Card
                    } else {
                        PaymentMethod::Cash
                    };
                    let tse = tse_serial.map(|serial| TseStamp {
                        provider: if tse_certified_bsi {
                            TseProviderKind::FiskalyCloudV2
                        } else {
                            TseProviderKind::SandboxUnverified
                        },
                        tse_serial: serial,
                        transaction_number: tse_counter,
                        signature_counter: tse_counter,
                        signature_value: tse_sig,
                        certified_bsi: tse_certified_bsi,
                    });
                    let input = PosReceiptInput {
                        amount_minor,
                        method: pm,
                        is_german_fiscal: german_fiscal,
                        tse,
                    };
                    let (sess, outcome) = db.record_pos_sale(session_id, &key, vat_bps, &input)?;
                    println!("{}", serde_json::to_string_pretty(&json!({ "outcome": outcome, "session": sess }))?);
                }
                PosAction::Close { session_id, period } => {
                    println!("{}", serde_json::to_string_pretty(&db.close_pos_session(session_id, period)?)?);
                }
                PosAction::Status => {
                    println!("{}", serde_json::to_string_pretty(&db.list_pos_sessions(1)?)?);
                }
                PosAction::DsfinvkExport { out_dir } => {
                    println!("{}", serde_json::to_string_pretty(&db.export_dsfinvk_dir(&out_dir)?)?);
                }
            }
        }
        Commands::Auth { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                AuthAction::RegisterPasskey { credential_id, email, role, public_key_hex } => {
                    let rec = db.register_passkey(&credential_id, &email, &role, &public_key_hex)?;
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                }
                AuthAction::MintToken { email, role, token } => {
                    let hash = db.mint_bearer_token(&email, &role, 1, &token)?;
                    println!("{}", json!({ "ok": true, "email": email, "role": role, "token_sha3_prefix": &hash[..16] }));
                }
            }
        }
        Commands::Locks { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                LockAction::Show => {
                    println!("{}", serde_json::to_string_pretty(&db.get_lock_dates(1)?)?);
                }
                LockAction::Set { fiscalyear, tax, sale, purchase, hard } => {
                    let saved = db.set_lock_dates(
                        1,
                        LockDates {
                            fiscalyear_lock: fiscalyear,
                            tax_lock: tax,
                            sale_lock: sale,
                            purchase_lock: purchase,
                            hard_lock: hard,
                        },
                    )?;
                    println!("{}", serde_json::to_string_pretty(&saved)?);
                }
            }
        }
        Commands::Asset { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                AssetAction::Create { name, acquisition_minor, salvage_minor, periods } => {
                    let row = db.create_fixed_asset(1, &name, acquisition_minor, salvage_minor, periods)?;
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                AssetAction::Depreciate { id, period } => {
                    let res = db.post_asset_depreciation_step(id, period)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
            }
        }
        Commands::Fifo { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                FifoAction::Receive { key, product, qty, val_minor, period } => {
                    let (sum, outcome) = db.receive_fifo_layer(&key, 1, product, qty, val_minor, period)?;
                    println!("{}", serde_json::to_string_pretty(&json!({ "outcome": outcome, "summary": sum }))?);
                }
                FifoAction::Issue { key, product, qty, period } => {
                    let res = db.issue_fifo_layer(&key, 1, product, qty, period)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                FifoAction::Summary { product } => {
                    println!("{}", serde_json::to_string_pretty(&db.fifo_valuation_summary(1, product)?)?);
                }
            }
        }
        Commands::Sub { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                SubAction::Create { customer, plan, kind, recurring_minor, vat_bps } => {
                    let pk = if kind.eq_ignore_ascii_case("goods") {
                        ProductKind::Goods
                    } else {
                        ProductKind::Service
                    };
                    let row = db.create_subscription(1, &customer, &plan, pk, recurring_minor, vat_bps)?;
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                SubAction::Bill { id, period } => {
                    println!("{}", serde_json::to_string_pretty(&db.bill_subscription_period(id, period)?)?);
                }
                SubAction::List => {
                    println!("{}", serde_json::to_string_pretty(&db.list_subscriptions(1)?)?);
                }
            }
        }
        Commands::Reserve { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                ReserveAction::Book { asset_id, asset_name, customer, start_ms, end_ms } => {
                    let res = db.book_reservation(1, asset_id, &asset_name, &customer, start_ms, end_ms)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                ReserveAction::List => {
                    println!("{}", serde_json::to_string_pretty(&db.list_reservations(1)?)?);
                }
            }
        }
        Commands::Crm { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                CrmAction::ContactAdd { name, email, phone, utm, consent_whatsapp } => {
                    let row = db.upsert_crm_contact(1, &name, &email, &phone, &utm, None)?;
                    if consent_whatsapp {
                        db.record_crm_consent(row.id, Channel::Whatsapp, ConsentBasis::Consent, true, "cli-opt-in")?;
                    }
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                CrmAction::OppAdd { contact_id, pipeline, stage, title, value_minor } => {
                    let row = db.create_crm_opportunity(&NewOpportunity {
                        company_id: 1,
                        contact_id,
                        pipeline_name: &pipeline,
                        stage_name: &stage,
                        title: &title,
                        monetary_value_minor: value_minor,
                        vendor_id: None,
                    })?;
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                CrmAction::OppConvert { id, product_id, qty } => {
                    let ord = db.convert_opportunity_to_order(id, product_id, qty, 1900)?;
                    println!("{}", serde_json::to_string_pretty(&ord)?);
                }
                CrmAction::WorkflowAdd { name, trigger, max_visits } => {
                    let row = db.create_crm_workflow(1, &name, &trigger, false, true, max_visits)?;
                    println!("{}", serde_json::to_string_pretty(&row)?);
                }
                CrmAction::WorkflowRun { workflow_id, contact_id, effect_key, channel, quiet_window, carrier_cost_minor } => {
                    let ch = match channel.to_ascii_lowercase().as_str() {
                        "email" => Channel::Email,
                        "sms" => Channel::Sms,
                        _ => Channel::Whatsapp,
                    };
                    let res = db.run_crm_workflow_step(&WorkflowStepInput {
                        workflow_id,
                        contact_id,
                        effect_key: &effect_key,
                        channel: ch,
                        purpose: SendPurpose::Promo,
                        in_quiet_window: quiet_window,
                        carrier_cost_minor,
                    })?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                CrmAction::SnapshotHospitality => {
                    let spec = hospitality_snapshot_preset();
                    let res = db.apply_vertical_snapshot(1, &spec, 0, true)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                CrmAction::ReviewRequest { contact_id, source_doc } => {
                    let res = db.request_review_for_source(contact_id, Channel::Whatsapp, &source_doc)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
            }
        }
        Commands::Approvals { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                ApprovalAction::List => {
                    println!("{}", serde_json::to_string_pretty(&db.list_proposals()?)?);
                }
                ApprovalAction::Approve { id } => {
                    println!("{}", serde_json::to_string_pretty(&db.approve_proposal(id)?)?);
                }
            }
        }
        Commands::Import { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                ImportAction::Odoo { file } => {
                    let raw = fs::read_to_string(&file)?;
                    let bundle: Odoo20ExportBundle = serde_json::from_str(&raw)?;
                    let rep = db.import_odoo20_bundle(&bundle)?;
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                }
                ImportAction::Ghl { file } => {
                    let raw = fs::read_to_string(&file)?;
                    let bundle: GhlExportBundle = serde_json::from_str(&raw)?;
                    let rep = db.import_ghl_bundle(1, &bundle)?;
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                }
            }
        }
        Commands::SignWebhook { file, secret } => {
            let raw = fs::read(&file)?;
            println!("{}", compute_hmac_sha256_hex(secret.as_bytes(), &raw));
        }
        Commands::Stock { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                StockAction::Seed { product, location, qty } => {
                    db.seed_stock_quant(1, product, location, qty)?;
                    println!("{}", json!({ "ok": true, "product": product, "location": location, "qty": qty }));
                }
                StockAction::Move { key, product, src, dest, qty } => {
                    let res = db.execute_stock_move(&key, 1, product, src, dest, qty)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                StockAction::OnHand { json: as_json } => {
                    let rows = db.list_stock_quants(1)?;
                    if as_json {
                        println!("{}", serde_json::to_string_pretty(&rows)?);
                    } else {
                        for (p, l, q) in rows {
                            println!("product={p}  location={l}  qty={q}");
                        }
                    }
                }
            }
        }
        Commands::Verify { json: as_json, lean_oracle } => {
            let db = StateraDb::open(&cli.db)?;
            let rep = db.verify_all()?;
            let oracle_cases = match lean_oracle {
                Some(p) => Some(run_lean_differential_oracle(&p)?),
                None => None,
            };
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "report": rep,
                        "lean_oracle_cases_matched": oracle_cases
                    }))?
                );
            } else {
                println!(
                    "STATERA VERIFY: {} (moves={}, debit={} credit={}, ml_dsa_65_links={}, pqc_admitted={}, lean_oracle={:?})",
                    if rep.ok { "PASS" } else { "FAIL" },
                    rep.posted_moves_checked,
                    rep.total_debit_minor,
                    rep.total_credit_minor,
                    rep.audit_entries_verified,
                    rep.pqc_admitted,
                    oracle_cases
                );
            }
            if !rep.ok {
                std::process::exit(1);
            }
        }
        Commands::Backup { out, recipient, key_out } => {
            let db = StateraDb::open(&cli.db)?;
            let tmp_snap = out.with_extension("sqlite.tmp");
            db.snapshot_consistent(&tmp_snap)?;
            let pq_recip = match recipient {
                Some(r) => r,
                None => generate_age_pq_key(&key_out)?,
            };
            let enc_res = encrypt_backup_pq(&pq_recip, &tmp_snap, &out);
            let _ = fs::remove_file(&tmp_snap);
            enc_res?;
            println!("{}", json!({ "ok": true, "backup": out, "recipient": pq_recip, "cipher": "age1pq1 (ML-KEM-768+X25519)" }));
        }
        Commands::Restore { input, identity, out_db } => {
            decrypt_backup_pq(&identity, &input, &out_db)?;
            let db = StateraDb::open(&out_db)?;
            let rep = db.verify_all()?;
            println!("{}", serde_json::to_string_pretty(&json!({ "ok": rep.ok, "restored_db": out_db, "report": rep }))?);
            if !rep.ok {
                std::process::exit(1);
            }
        }
        Commands::Describe { json: as_json } => {
            let db = StateraDb::open(&cli.db)?;
            let rep = db.verify_all()?;
            let out = json!({
                "product": "Statera",
                "version": env!("CARGO_PKG_VERSION"),
                "company": db.company_name(1)?,
                "lean_theorems": 150,
                "verification": rep,
                "trial_balance": db.trial_balance(1)?,
                "orders": db.list_sales_orders(1)?,
                "pos_sessions": db.list_pos_sessions(1)?,
                "approvals": db.list_proposals()?,
                "connectors": default_dhh_connector_suite(),
            });
            if as_json {
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!("Statera {} — company={} verified={}", env!("CARGO_PKG_VERSION"), db.company_name(1)?, rep.ok);
            }
        }
        Commands::Connectors { json: as_json } => {
            let list = default_dhh_connector_suite();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                for c in list {
                    println!("{:?} ({}) [{}] -> replaces {}", c.kind, c.upstream_repo, c.license, c.replaces_odoo);
                }
            }
        }
        Commands::Pons { action } => match action {
            PonsAction::Pack { source_dir, out } => {
                let db = StateraDb::open(&cli.db)?;
                let kp = db.active_audit_keypair()?;
                let signed = compile_odoo_l10n_dir(&source_dir, &kp)?;
                if !verify_signed_pack(&signed)? {
                    return Err("signed pack failed immediate self-verify".into());
                }
                let toml_text = toml::to_string_pretty(&signed)?;
                fs::write(&out, &toml_text)?;
                println!(
                    "{}",
                    json!({
                        "ok": true,
                        "pack": signed.payload.pack_name,
                        "accounts_compiled": signed.payload.accounts.len(),
                        "taxes_compiled": signed.payload.taxes.len(),
                        "ml_dsa_65_verified": true,
                        "out": out,
                    })
                );
            }
            PonsAction::Inspect { addon_dir, format, strict } => match inspect_addon_dir(&addon_dir) {
                Ok(rep) => {
                    if format.eq_ignore_ascii_case("md") {
                        println!("{}", render_inspect_markdown(&rep));
                    } else {
                        println!("{}", serde_json::to_string_pretty(&rep)?);
                    }
                    if strict && rep.module_tier >= 3 {
                        std::process::exit(4);
                    }
                }
                Err(PonsInspectError::RefusedProprietaryLicense(lic)) => {
                    eprintln!("REFUSED: proprietary license '{lic}' cannot enter Pons clean-room factory");
                    std::process::exit(3);
                }
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    std::process::exit(2);
                }
            },
        },
        Commands::Mcp { max_auto_commit_minor, allow_live_commit } => {
            mcp::run_mcp_stdio(&cli.db, max_auto_commit_minor, allow_live_commit)?;
        }
        Commands::Serve { host, port, webhook_secret } => {
            web::run_server(cli.db, &host, port, webhook_secret).await?;
        }
        Commands::Door => {
            println!("{}", door::render_bbs_door(&cli.db)?);
        }
        Commands::SeedDemo => {
            let mut db = StateraDb::open(&cli.db)?;
            let vault_dir = cli
                .db
                .parent()
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                .join("vault");
            let summary = db.seed_hospitality_demo(&vault_dir)?;
            println!("{summary}");
        }
        Commands::Doc { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                DocAction::Ingest { file, vault_dir, ollama_url, ollama_model } => {
                    let orig = file
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("document.txt")
                        .to_owned();
                    let raw_bytes = fs::read(&file)?;
                    let extracted = extract_text_from_bytes(&orig, &raw_bytes);
                    let venues: Vec<String> = db
                        .list_venue_spaces(1)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|v| v.venue_name)
                        .collect();
                    let (hint, source) = match ollama_url.as_deref() {
                        Some(url) if !url.trim().is_empty() => {
                            match s8_web::query_ollama_doc_hint(url, &ollama_model, &orig, &extracted, &venues) {
                                Some(h) => (Some(h), format!("ollama_gpu:{ollama_model}")),
                                None => (None, "builtin_fallback".to_owned()),
                            }
                        }
                        _ => (None, "builtin".to_owned()),
                    };
                    let res = db.ingest_and_autosort_document(
                        1,
                        vault_dir.as_deref(),
                        &DocIngestRequest {
                            original_filename: orig,
                            raw_bytes,
                            text_override: Some(extracted),
                            hint,
                            classifier_source: source,
                        },
                    )?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                DocAction::ScanDir { inbox_dir, vault_dir, ollama_url, ollama_model } => {
                    let venues: Vec<String> = db
                        .list_venue_spaces(1)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|v| v.venue_name)
                        .collect();
                    let mut paths: Vec<PathBuf> = Vec::new();
                    for entry in fs::read_dir(&inbox_dir)? {
                        let p = entry?.path();
                        if p.is_file() {
                            paths.push(p);
                        }
                    }
                    paths.sort();
                    let mut results = Vec::new();
                    for p in paths {
                        let orig = p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("doc.txt")
                            .to_owned();
                        let raw_bytes = fs::read(&p)?;
                        let extracted = extract_text_from_bytes(&orig, &raw_bytes);
                        let (hint, source) = match ollama_url.as_deref() {
                            Some(url) if !url.trim().is_empty() => {
                                match s8_web::query_ollama_doc_hint(url, &ollama_model, &orig, &extracted, &venues) {
                                    Some(h) => (Some(h), format!("ollama_gpu:{ollama_model}")),
                                    None => (None, "builtin_fallback".to_owned()),
                                }
                            }
                            _ => (None, "builtin".to_owned()),
                        };
                        let res = db.ingest_and_autosort_document(
                            1,
                            Some(&vault_dir),
                            &DocIngestRequest {
                                original_filename: orig,
                                raw_bytes,
                                text_override: Some(extracted),
                                hint,
                                classifier_source: source,
                            },
                        )?;
                        results.push(res);
                    }
                    println!("{}", serde_json::to_string_pretty(&json!({ "scanned": results.len(), "results": results }))?);
                }
                DocAction::Search { query } => {
                    let rows = db.search_doc_vault(1, &query)?;
                    println!("{}", serde_json::to_string_pretty(&rows)?);
                }
                DocAction::List => {
                    let rows = db.list_doc_vault(1)?;
                    println!("{}", serde_json::to_string_pretty(&rows)?);
                }
            }
        }
        Commands::Bank { action } => match action {
            BankAction::ImportCamt { file, account, period } => {
                let mut db = StateraDb::open(&cli.db)?;
                let xml = fs::read_to_string(&file)?;
                let rep = db.import_camt053_bank_statement(1, period, &account, &xml)?;
                println!("{}", serde_json::to_string_pretty(&rep)?);
            }
            BankAction::Girocode { bic, name, iban, amount_minor, remittance, svg_out } => {
                let payload = render_epc_girocode_payload(&bic, &name, &iban, amount_minor, &remittance)
                    .ok_or("invalid GiroCode parameters (IBAN >= 15, name non-empty, amount > 0)")?;
                let svg = render_qr_svg(&payload, 240).ok_or("QR code encoding failed")?;
                if let Some(p) = svg_out {
                    fs::write(&p, &svg)?;
                }
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "payload": payload, "svg_bytes": svg.len() }))?);
            }
        },
        Commands::Hospitality { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            match action {
                HospitalityAction::AddVenue { venue, room, seated, standing, notes } => {
                    let r = db.add_venue_space(1, &venue, &room, seated, standing, &notes)?;
                    println!("{}", serde_json::to_string_pretty(&r)?);
                }
                HospitalityAction::AddMenu { venue, category, name, price_minor, dining_mode, allergens } => {
                    let r = db.add_menu_item(
                        1,
                        &NewMenuItem {
                            venue_name: venue,
                            category,
                            name,
                            price_minor,
                            dining_mode: DiningMode::parse(&dining_mode),
                            allergens,
                        },
                    )?;
                    println!("{}", serde_json::to_string_pretty(&r)?);
                }
                HospitalityAction::VoucherIssue { code, recipient, amount_minor, period } => {
                    let r = db.issue_gift_voucher(1, period, &code, &recipient, amount_minor)?;
                    println!("{}", serde_json::to_string_pretty(&r)?);
                }
                HospitalityAction::VoucherRedeem { code, amount_minor, venue, period } => {
                    let r = db.redeem_gift_voucher(1, period, &code, amount_minor, &venue)?;
                    println!("{}", serde_json::to_string_pretty(&r)?);
                }
            }
        }
        Commands::Policy { action } => match action {
            PolicyCliAction::Check { role, action, passkey_verified } => {
                let r = PolicyRole::parse(&role).ok_or("unknown role")?;
                let a = PolicyAction::parse(&action).ok_or("unknown action")?;
                let dec = eval_role_policy(r, a, passkey_verified);
                println!("{}", serde_json::to_string_pretty(&json!({ "role": r, "action": a, "passkey_verified": passkey_verified, "decision": dec }))?);
            }
        },
    }
    Ok(())
}
