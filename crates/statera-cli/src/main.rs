//! `statera` binary entrypoint delegating to [`statera_cli::cli::run`].

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    statera_cli::cli::run().await
}
