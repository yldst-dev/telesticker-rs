use anyhow::Result;
use dotenvy::dotenv;

mod app;
mod model;
mod telegram;
mod ui;
mod validation;

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();
    let mut app = app::App::new();
    app.run().await
}
