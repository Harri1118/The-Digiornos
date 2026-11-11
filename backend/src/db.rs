use sqlx::{PgPool, postgres::PgPoolOptions};

/// Connects to Postgres and brings the schema up to date. Migrations are embedded in the
/// binary, so a deploy needs nothing but DATABASE_URL.
pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(url)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}
