use axum::Json;

use crate::auth::CurrentAccount;
use crate::entities::account::Account;

/// GET /me: the logged-in account.
pub async fn me(current: CurrentAccount) -> Json<Account> {
    Json(current.account)
}
