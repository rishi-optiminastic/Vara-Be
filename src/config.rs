use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub better_auth_secret: String,
    pub wallet_deposit_receiver_sepolia: Option<String>,
    pub sepolia_rpc_url: String,
    pub bind_addr: String,
    pub allowed_origin: String,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            database_url: env::var("DATABASE_URL").expect("DATABASE_URL is required"),
            better_auth_secret: env::var("BETTER_AUTH_SECRET")
                .unwrap_or_else(|_| "dev-secret-replace-me-32-chars-long".to_string()),
            wallet_deposit_receiver_sepolia: env::var("WALLET_DEPOSIT_RECEIVER_SEPOLIA").ok(),
            sepolia_rpc_url: env::var("SEPOLIA_RPC_URL")
                .unwrap_or_else(|_| "https://ethereum-sepolia-rpc.publicnode.com".to_string()),
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8000".to_string()),
            allowed_origin: env::var("NEXT_PUBLIC_APP_URL")
                .unwrap_or_else(|_| "http://localhost:3000".to_string()),
        }
    }
}
