//! Ledger consistency check. Every rule returns the rows that break it;
//! a healthy ledger returns none. Run daily and on demand by an admin.

use serde::Serialize;
use sqlx::PgPool;

use crate::error::AppResult;

#[derive(Debug, Serialize)]
pub struct Rule {
    pub name: &'static str,
    pub failures: usize,
    pub sample: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub ok: bool,
    pub rules: Vec<Rule>,
}

/// (name, SQL returning one text column per broken row)
const RULES: &[(&str, &str)] = &[
    ("ledger nets to zero (posted and pending)", r#"
        SELECT 'posted ' || SUM("creditsPostedMicros" - "debitsPostedMicros") || ' pending ' || SUM("creditsPendingMicros" - "debitsPendingMicros")
        FROM ledger_account
        HAVING SUM("creditsPostedMicros" - "debitsPostedMicros") <> 0 OR SUM("creditsPendingMicros" - "debitsPendingMicros") <> 0"#),
    ("account totals equal the sum of their transfers", r#"
        SELECT a.id FROM ledger_account a
        LEFT JOIN LATERAL (SELECT
            COALESCE(SUM("amountMicros") FILTER (WHERE "debitAccountId" = a.id AND status = 'posted'), 0) AS dp,
            COALESCE(SUM("amountMicros") FILTER (WHERE "creditAccountId" = a.id AND status = 'posted'), 0) AS cp,
            COALESCE(SUM("amountMicros") FILTER (WHERE "debitAccountId" = a.id AND status = 'pending'), 0) AS dn,
            COALESCE(SUM("amountMicros") FILTER (WHERE "creditAccountId" = a.id AND status = 'pending'), 0) AS cn
          FROM ledger_transfer WHERE "debitAccountId" = a.id OR "creditAccountId" = a.id) t ON true
        WHERE a."debitsPostedMicros" <> t.dp OR a."creditsPostedMicros" <> t.cp
           OR a."debitsPendingMicros" <> t.dn OR a."creditsPendingMicros" <> t.cn"#),
    ("wallet balance and reserved match the ledger", r#"
        SELECT w."userId" FROM wallet w
        LEFT JOIN ledger_account a ON a."userId" = w."userId" AND a.code = 'advertiser_wallet'
        WHERE w."balanceMicros" <> COALESCE(a."creditsPostedMicros" - a."debitsPostedMicros", 0)
           OR w."reservedMicros" <> COALESCE(a."debitsPendingMicros", 0)"#),
    ("campaign reserved matches its hold", r#"
        SELECT c.id FROM campaign c
        LEFT JOIN ledger_transfer t ON t.id = c."holdTransferId" AND t.status = 'pending'
        WHERE c."reservedMicros" <> COALESCE(t."amountMicros", 0)"#),
    ("only active campaigns hold funds", r#"
        SELECT c.id FROM campaign c
        JOIN ledger_transfer t ON t.id = c."holdTransferId" AND t.status = 'pending'
        WHERE c.status <> 'ACTIVE'"#),
    ("publisher available matches the ledger", r#"
        SELECT pw."publisherId" FROM publisher_wallet pw
        LEFT JOIN ledger_account a ON a."publisherId" = pw."publisherId" AND a.code = 'publisher_available'
        WHERE pw."availableMicros" <> COALESCE(a."creditsPostedMicros" - a."debitsPostedMicros", 0)"#),
    ("publisher open earnings match the ledger", r#"
        SELECT pw."publisherId" FROM publisher_wallet pw
        LEFT JOIN ledger_account a ON a."publisherId" = pw."publisherId" AND a.code = 'publisher_pending'
        LEFT JOIN (SELECT "publisherWalletId", SUM("netMicros") AS net FROM publisher_earning
                   WHERE "statementId" IS NULL AND status IN ('PENDING', 'CLEARED') GROUP BY 1) e ON e."publisherWalletId" = pw.id
        WHERE COALESCE(e.net, 0) <> COALESCE(a."creditsPostedMicros" - a."debitsPostedMicros", 0)"#),
    ("every paid order has exactly its top-up transfer", r#"
        SELECT p."providerOrderId" FROM payment_order p
        LEFT JOIN ledger_transfer t ON t.id = p."transferId"
        WHERE p.status = 'paid' AND (t.id IS NULL OR t."amountMicros" <> p."amountMicros" OR t.status <> 'posted')"#),
    ("spend batches add up to campaign spend", r#"
        SELECT c.id FROM campaign c
        JOIN (SELECT "campaignId", SUM("billedMicros") AS billed FROM ad_spend_batch GROUP BY 1) b ON b."campaignId" = c.id
        WHERE c."spentMicros" < b.billed"#),
];

pub async fn run(db: &PgPool) -> AppResult<Report> {
    let mut rules = Vec::with_capacity(RULES.len());
    for (name, sql) in RULES {
        let rows: Vec<String> = sqlx::query_scalar(sql).fetch_all(db).await?;
        rules.push(Rule { name, failures: rows.len(), sample: rows.into_iter().take(5).collect() });
    }
    let ok = rules.iter().all(|r| r.failures == 0);
    Ok(Report { ok, rules })
}
