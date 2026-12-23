//! Domain subcommand `clap` enums for POS, Auth, Approvals, Import, CRM, Stock, Pons,
//! Locks, Assets, FIFO, Subscriptions, Reservations, Docs, Banking, Hospitality & Policy.

use std::path::PathBuf;

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum PosAction {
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
        tse_tx_number: u64,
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
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuthAction {
    /// Mint a single-use QR passkey enrollment invite link (zero-password staff/owner onboarding)
    Invite {
        #[arg(long)]
        email: String,
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long, default_value = "owner")]
        role: String,
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long, default_value_t = 48)]
        ttl_hours: i64,
        #[arg(long, default_value = "")]
        venue: String,
    },
    RegisterPasskey {
        #[arg(long)]
        credential_id: String,
        #[arg(long)]
        email: String,
        #[arg(long, default_value = "owner")]
        role: String,
        #[arg(long)]
        public_key_hex: String,
    },
    MintToken {
        #[arg(long)]
        email: String,
        #[arg(long, default_value = "owner")]
        role: String,
        #[arg(long)]
        token: String,
    },
}

#[derive(Debug, Clone, Copy, Subcommand)]
pub enum ApprovalAction {
    List,
    Approve {
        #[arg(long)]
        id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum ImportAction {
    /// Import contacts, products, or accounts from a legacy export bundle (`--format erp|crm`)
    Bundle {
        #[arg(long, default_value = "erp")]
        format: String,
        #[arg(long)]
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum CrmAction {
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
pub enum StockAction {
    Seed {
        #[arg(long)]
        product: u64,
        #[arg(long)]
        location: u64,
        #[arg(long)]
        qty: u64,
    },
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
    OnHand {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum PonsAction {
    Pack {
        #[arg(long)]
        source_dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    Inspect {
        addon_dir: PathBuf,
        #[arg(long, default_value = "json")]
        format: String,
        #[arg(long, default_value_t = false)]
        strict: bool,
    },
}

#[derive(Debug, Clone, Copy, Subcommand)]
pub enum LockAction {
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
pub enum AssetAction {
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
pub enum FifoAction {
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
pub enum SubAction {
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
pub enum ReserveAction {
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
pub enum DocAction {
    Ingest {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long)]
        vault_dir: Option<PathBuf>,
        #[arg(long, env = "STATERA_OLLAMA_URL")]
        ollama_url: Option<String>,
        #[arg(long, env = "STATERA_OLLAMA_MODEL", default_value = "llava:latest")]
        ollama_model: String,
    },
    ScanDir {
        #[arg(long)]
        inbox_dir: PathBuf,
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long)]
        vault_dir: PathBuf,
        #[arg(long, env = "STATERA_OLLAMA_URL")]
        ollama_url: Option<String>,
        #[arg(long, env = "STATERA_OLLAMA_MODEL", default_value = "llava:latest")]
        ollama_model: String,
    },
    Search {
        #[arg(long)]
        query: String,
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    List {
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum BankAction {
    ImportCamt {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value = "")]
        account: String,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    Girocode {
        #[arg(long, default_value = "")]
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
pub enum HospitalityAction {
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
pub enum PolicyCliAction {
    Check {
        #[arg(long)]
        role: String,
        #[arg(long)]
        action: String,
        #[arg(long, default_value_t = false)]
        passkey_verified: bool,
    },
}
