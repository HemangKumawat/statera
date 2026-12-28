//! Top-level `clap` command definitions for the `statera` single-binary CLI.

#[path = "args_ops.rs"]
mod ops;

pub use ops::*;
pub use super::workflow_cli::WorkflowAction;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "statera",
    version = statera_core::ota_update::compiled_release_version(),
    about = "Statera — Local-first, modular, verified operations OS"
)]
pub struct Cli {
    /// Path to the Statera `SQLite` database file (defaults to `STATERA_DB` or `./statera.db`)
    #[arg(long, global = true, env = "STATERA_DB", default_value = "statera.db")]
    pub db: PathBuf,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Initialize an organization with a German SKR03/SKR04/SKR42/Drittmittel chart & external 0600 audit signing key
    Init {
        #[arg(long, default_value = "Statera GmbH")]
        name: String,
        #[arg(long, default_value = "DE")]
        country: String,
        #[arg(long, default_value = "de_skr03")]
        preset: String,
        #[arg(long, default_value = "")]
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
    /// Run full self-verification (signed audit chain, trial balance, external key, optional differential verification)
    Verify {
        #[arg(long)]
        json: bool,
        /// Optional path to a formal oracle directory or file for live differential verification
        #[arg(long = "oracle", alias = "lean-oracle")]
        lean_oracle: Option<PathBuf>,
    },
    /// Create a consistent online SQLite snapshot encrypted for disaster recovery
    Backup {
        #[arg(long)]
        out: PathBuf,
        #[arg(long, env = "STATERA_BACKUP_RECIPIENT")]
        recipient: Option<String>,
        /// Output path for newly generated backup key (MUST NOT be in the same dir as `--out`)
        #[arg(long)]
        key_out: Option<PathBuf>,
        /// Immediately decrypt to a temp file and run `verify_all()` to prove backup recoverability
        #[arg(long, default_value_t = false)]
        verify_restore: bool,
        /// Identity file to use for `--verify-restore` when encrypting with `--recipient`
        #[arg(long)]
        identity: Option<PathBuf>,
    },
    /// Restore an encrypted disaster-recovery backup and immediately self-verify it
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
    /// Legacy ERP static pack compiler & migration compatibility tool
    Pons {
        #[command(subcommand)]
        action: PonsAction,
    },
    /// Launch live stdio MCP JSON-RPC 2.0 server with spend-cap & role bounds
    Mcp {
        #[arg(long, default_value_t = 50_000)]
        max_auto_commit_minor: u64,
        #[arg(long, default_value_t = false)]
        allow_live_commit: bool,
    },
    /// Product catalog (SKU, GS1 barcode, VAT rate)
    Product {
        #[command(subcommand)]
        action: ProductAction,
    },
    /// Order-to-Cash lifecycle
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
    /// Five-tier monotonic accounting lock-date hierarchy
    Locks {
        #[command(subcommand)]
        action: LockAction,
    },
    /// Fixed assets & exact straight-line depreciation boards
    Asset {
        #[command(subcommand)]
        action: AssetAction,
    },
    /// FIFO inventory valuation layers (`SUM(layers) == GL Stock 3980`)
    Fifo {
        #[command(subcommand)]
        action: FifoAction,
    },
    /// Recurring subscriptions & idempotent period billing
    Sub {
        #[command(subcommand)]
        action: SubAction,
    },
    /// Half-open `[start_ms, end_ms)` non-overlapping venue/asset reservations
    Reserve {
        #[command(subcommand)]
        action: ReserveAction,
    },
    /// Growth CRM, DSGVO Consent/DND, Pipelines, Workflows & Signed Snapshots
    Crm {
        #[command(subcommand)]
        action: CrmAction,
    },
    /// Auto-Sorting & Auto-Renaming `GoBD` Document Vault (local search + optional Ollama)
    Doc {
        #[command(subcommand)]
        action: DocAction,
    },
    /// Open Banking (`CAMT.053`, `SEPA GiroCode QR`, `DATEV EXTF`)
    Bank {
        #[command(subcommand)]
        action: BankAction,
    },
    /// Hospitality multi-venue spaces, 19%/7% menu catalog, Gift Vouchers & Loyalty
    Hospitality {
        #[command(subcommand)]
        action: HospitalityAction,
    },
    /// Role-based access control policy evaluation
    Policy {
        #[command(subcommand)]
        action: PolicyCliAction,
    },
    /// Signed OTA patch manifests & atomic A/B host runner export
    Ota {
        #[command(subcommand)]
        action: crate::cli::ota_cli::OtaCliAction,
    },
    /// Human co-sign approval queue for draft bills
    Approvals {
        #[command(subcommand)]
        action: ApprovalAction,
    },
    /// Lossless external ERP & CRM JSON/CSV importers
    Import {
        #[command(subcommand)]
        action: ImportAction,
    },
    /// Sign a `statera.thread/1` webhook payload with `HMAC-SHA256`
    SignWebhook {
        #[arg(long)]
        file: PathBuf,
        #[arg(
            long,
            env = "STATERA_WEBHOOK_SECRET",
            default_value = "statera-dev-webhook-secret"
        )]
        secret: String,
    },
    /// Serve Statera HTTP or native TLS 1.3 HTTPS server
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "PORT", default_value_t = 8080)]
        port: u16,
        #[arg(
            long,
            env = "STATERA_WEBHOOK_SECRET",
            default_value = "statera-dev-webhook-secret"
        )]
        webhook_secret: String,
        /// POS fiscal runtime mode (`de_prod` refuses uncertified TSE; `dev_sandbox` marks receipts unverified)
        #[arg(long, env = "STATERA_FISCAL_MODE", default_value = "de_prod")]
        fiscal_mode: String,
        /// Optional PEM certificate chain to enable native TLS 1.3 HTTPS
        #[arg(long, env = "STATERA_TLS_CERT")]
        tls_cert: Option<PathBuf>,
        /// Optional PEM private key paired with `--tls-cert`
        #[arg(long, env = "STATERA_TLS_KEY")]
        tls_key: Option<PathBuf>,
    },
    /// Render the terminal status door
    Door,
    /// Seed a zero-PII multi-entity demo workspace
    SeedDemo,
    /// One-command interactive demo (seeds sample workspace & launches UI; auto-seals on first Owner passkey)
    Demo {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8080)]
        port: u16,
    },
    /// Lossless scoped migration commands from legacy ERP bundles
    Migrate {
        #[command(subcommand)]
        action: MigrateAction,
    },
    /// Parallel-period multi-entity trial-balance diff against a legacy ERP export
    DiffLedger {
        #[arg(long, default_value_t = true)]
        all_entities: bool,
        #[arg(long)]
        expected: PathBuf,
    },
    /// Sign or verify extension packs (`statera cartridges verify --dir cartridges`)
    Cartridges {
        #[command(subcommand)]
        action: CartridgesAction,
    },
    /// Enable/disable workspace modules, apply organization profiles, or install/remove extension packs
    Module {
        #[command(subcommand)]
        action: ModuleAction,
    },
    /// Manage Omarchy-style custom workflows (`list`, `init`, `load-dir`, `export`, `install <url>`, `remove`)
    Workflow {
        #[command(subcommand)]
        action: WorkflowAction,
    },
    /// Ground-truth self-diagnosis for owners and AI agents (ledger, modules, banks, CLIs, open notes)
    Doctor {
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Self-describing CLI command table (`--group <g> --json`, Omarchy `bin/omarchy` style)
    Commands {
        #[arg(long, default_value = "")]
        group: String,
        #[arg(long)]
        json: bool,
    },
    /// DHH × Omarchy AI-Native agent tools (`skills-link`, `mcp-config`, `manifest`, `make`, `notes`, `look`)
    Agent {
        #[command(subcommand)]
        action: crate::cli::agent_cli::AgentAction,
    },
    /// AI Commons spare-credit mega-prompt queue (`list`, `submit`, `donor-set`, `distribute`, `claim`, `release`, `complete`)
    Prompts {
        #[command(subcommand)]
        action: crate::cli::prompts_cli::PromptsAction,
    },
    /// GitHub-linked community upgrades & release consolidation (`list`, `link-github`, `propose`, `promote`, `apply-migration`)
    Upgrades {
        #[command(subcommand)]
        action: crate::cli::upgrades_cli::UpgradesAction,
    },
    /// Universal raw-data intake scanning, staging, and confidence-gated commit (`scan`, `list`, `commit`)
    Intake {
        #[command(subcommand)]
        action: crate::cli::intake_cli::IntakeAction,
    },
    /// Distroless container runtime (`boot`, `healthcheck`, `pre-backup`, `post-restore`)
    Container {
        #[command(subcommand)]
        action: crate::cli::container_cli::ContainerAction,
    },
    /// Signed statutory rulepacks (`status`, `verify`, `sign`, `sync`)
    Rules { #[command(subcommand)] action: crate::cli::rules_cli::RulesAction },
}

#[derive(Debug, Subcommand)]
pub enum ModuleAction {
    /// List workspace modules and installed extension packs for an organization
    List { #[arg(long, default_value_t = 1)] company: u64 },
    /// Enable a workspace module (and its required dependencies)
    Enable { id: String, #[arg(long, default_value_t = 1)] company: u64 },
    /// Disable a workspace module (use --cascade to disable dependent modules)
    Disable { id: String, #[arg(long, default_value_t = 1)] company: u64, #[arg(long)] cascade: bool },
    /// Apply a 1-click organization profile (`hospitality-de`, `agency-crm`, `retail-pos`, `minimal-books`, ...)
    Profile { slug: String, #[arg(long, default_value_t = 1)] company: u64 },
    /// Install an extension pack (built-in slug or custom extension)
    Install { slug: String, #[arg(long, default_value_t = 1)] company: u64, #[arg(long)] name: Option<String>, #[arg(long)] model: Option<String> },
    /// Fetch, validate, verify signature & install an extension `manifest.toml` from a GitHub URL over HTTPS
    InstallUrl { url: String, #[arg(long, default_value_t = 1)] company: u64, #[arg(long)] apply_profile: bool, #[arg(long, default_value_t = false)] allow_community_unsigned: bool },
    /// Upload & install a local extension `.toml` manifest (validates custom models & optional sibling `signature.hex`)
    Upload { path: PathBuf, #[arg(long, default_value_t = 1)] company: u64, #[arg(long)] apply_profile: bool, #[arg(long, default_value_t = false)] allow_community_unsigned: bool },
    /// Cleanly remove an installed extension pack (preserves `GoBD` history)
    Remove { slug: String, #[arg(long, default_value_t = 1)] company: u64 },
}

#[derive(Debug, Subcommand)]
pub enum CartridgesAction {
    /// Verify cryptographic signatures of all starter extension packs in `--dir`
    Verify {
        #[arg(long, default_value = "cartridges")]
        dir: PathBuf,
    },
    /// Sign all starter extension packs in `--dir` with a canonical `--keyfile` or fresh ephemeral release key
    SignPublic {
        #[arg(long, default_value = "cartridges")]
        dir: PathBuf,
        #[arg(long)]
        keyfile: Option<PathBuf>,
    },
    /// Scaffold a fresh vertical extension pack (NGO, University, Clinic, Club, etc.)
    Init {
        slug: String,
        #[arg(long, default_value = "cartridges")]
        dir: PathBuf,
        #[arg(long, default_value = "custom")]
        kind: String,
    },
    /// Browse or search the Community Extension Registry (bundled offline or live GitHub URL over HTTPS)
    Registry {
        #[arg(long, default_value = "")]
        query: String,
        #[arg(long)]
        url: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MigrateAction {
    /// Migrate accounting core books or inventory valuation layers from a legacy ERP export bundle
    ErpBundle {
        #[arg(long, default_value = "core-books")] scope: String,
        #[arg(long)] bundle: PathBuf,
        #[arg(long)] filestore: Option<PathBuf>,
    },
    /// Idempotently migrate historical & future banquet events from legacy PMS JSON/CSV or Excel schedules
    BanquetEvents {
        #[arg(long)] file: PathBuf,
        #[arg(long, default_value_t = 1)] company: u64,
        #[arg(long, default_value = "auto")] format: String,
        #[arg(long, default_value = "")] venue: String,
        #[arg(long, default_value = "pms_banquet")] source_model: String,
    },
    /// Import legacy POS/till Z-reports or delivery portal payout files into balanced GL entries
    TillExport {
        #[arg(long)] kind: String,
        #[arg(long)] file: PathBuf,
        #[arg(long, default_value_t = 1)] company: u64,
        #[arg(long, default_value = "")] venue: String,
        #[arg(long, default_value = "")] portal: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum LedgerAction {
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
    InvoiceDe {
        #[arg(long)]
        key: String,
        #[arg(long)]
        number: String,
        #[arg(long)]
        buyer: String,
        #[arg(long, default_value = "")]
        buyer_vat: String,
        #[arg(long)]
        description: String,
        #[arg(long)]
        net_minor: u64,
        #[arg(long, default_value_t = 1900)]
        rate_bps: u64,
        #[arg(long)]
        leitweg_id: Option<String>,
        #[arg(long)]
        xml_out: Option<PathBuf>,
    },
    Reverse {
        #[arg(long)]
        key: String,
        #[arg(long)]
        move_id: u64,
    },
    LockPeriod {
        #[arg(long)]
        period: u64,
    },
    TrialBalance {
        #[arg(long)]
        json: bool,
    },
    DatevExport {
        #[arg(long)]
        out: PathBuf,
    },
    Camt053Import {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    Ustva {
        #[arg(long, default_value_t = 202_612)]
        period: u64,
    },
    SepaPain001 {
        #[arg(long)] msg_id: String,
        #[arg(long)] debtor_iban: String,
        #[arg(long)] creditor: String,
        #[arg(long)] creditor_iban: String,
        #[arg(long)] creditor_town: String,
        #[arg(long, default_value = "DE")] creditor_country: String,
        #[arg(long)] amount_minor: u64,
        #[arg(long)] remittance: String,
        #[arg(long, default_value = "unchecked")] vop_status: String,
        #[arg(long, default_value_t = false)] allow_close_match_override: bool,
        #[arg(long)] out: PathBuf,
    },
    GobdExport { #[arg(long)] out_dir: PathBuf },
}

#[derive(Debug, Subcommand)]
pub enum ProductAction {
    Add {
        #[arg(long)] sku: String,
        #[arg(long, default_value = "")] barcode: String,
        #[arg(long)] name: String,
        #[arg(long)] price_minor: u64,
        #[arg(long, default_value_t = 1900)] vat_bps: u64,
        #[arg(long, default_value_t = 0)] cost_minor: u64,
    },
    List,
}

#[derive(Debug, Subcommand)]
pub enum OrderAction {
    Create {
        #[arg(long)] reference: String,
        #[arg(long)] buyer: String,
        #[arg(long, default_value = "")] buyer_vat: String,
        #[arg(long)] product_id: u64,
        #[arg(long)] qty: u64,
        #[arg(long)] unit_net_minor: u64,
        #[arg(long, default_value_t = 1900)] vat_bps: u64,
    },
    Confirm { #[arg(long)] id: u64 },
    Deliver { #[arg(long)] id: u64, #[arg(long, default_value_t = 1)] src: u64, #[arg(long, default_value_t = 2)] dest: u64 },
    Invoice { #[arg(long)] id: u64, #[arg(long, default_value_t = 202_612)] period: u64, #[arg(long)] xml_out: Option<PathBuf> },
    List,
}
