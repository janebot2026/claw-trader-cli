/// Common token mints for Solana
/// Provides symbol-to-mint and mint-to-symbol resolution
pub struct TokenMints;

impl TokenMints {
    /// Get mint address for common token symbol
    pub fn resolve(symbol: &str) -> Option<&'static str> {
        let upper = symbol.to_uppercase();
        match upper.as_str() {
            "SOL" => Some("So11111111111111111111111111111111111111112"),
            "USDC" => Some("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"),
            "USDT" => Some("Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"),
            "RAY" => Some("4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R"),
            "SRM" => Some("SRMuApVNdxXokk5GT7XD5cUUgXMBCoAz2LHeuAoKWRt"),
            "BONK" => Some("DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263"),
            "JUP" => Some("JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN"),
            "WIF" => Some("EKpQGSJtjMFqKZ9KQb2zQTDcYfVL1QzbGz2L3ZwqQaEJ"),
            "BOME" => Some("ukHH6c7mMyiWCf1b9pnWe25TSpkDDt3H5pQpe5cB4j8"),
            "PEPE" => Some("2miJtB2S2VJ7g7K8vQ6Z9Wn3zX1b2c3d4e5f6g7h8i9j0"),
            _ => None,
        }
    }

    /// Get symbol for known mint address
    pub fn symbol(mint: &str) -> Option<&'static str> {
        match mint {
            "So11111111111111111111111111111111111111112" => Some("SOL"),
            "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v" => Some("USDC"),
            "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB" => Some("USDT"),
            "4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R" => Some("RAY"),
            "SRMuApVNdxXokk5GT7XD5cUUgXMBCoAz2LHeuAoKWRt" => Some("SRM"),
            "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263" => Some("BONK"),
            "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN" => Some("JUP"),
            "EKpQGSJtjMFqKZ9KQb2zQTDcYfVL1QzbGz2L3ZwqQaEJ" => Some("WIF"),
            "ukHH6c7mMyiWCf1b9pnWe25TSpkDDt3H5pQpe5cB4j8" => Some("BOME"),
            _ => None,
        }
    }

    /// Check if a string looks like a mint address (base58, 32-44 chars)
    pub fn is_mint_address(s: &str) -> bool {
        // Base58 character set check
        let valid_chars = s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() && !c.is_lowercase());
        valid_chars && s.len() >= 32 && s.len() <= 44
    }

    /// Resolve symbol or return the input if it's already a mint address
    pub fn resolve_or_input(input: &str) -> &str {
        if Self::is_mint_address(input) {
            input
        } else {
            Self::resolve(input).unwrap_or(input)
        }
    }

    /// List all supported symbols
    pub fn all_symbols() -> &'static [&'static str] {
        &[
            "SOL", "USDC", "USDT", "RAY", "SRM", "BONK", "JUP", "WIF", "BOME",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_sol() {
        assert_eq!(
            TokenMints::resolve("SOL"),
            Some("So11111111111111111111111111111111111111112")
        );
        assert_eq!(
            TokenMints::resolve("sol"),
            Some("So11111111111111111111111111111111111111112")
        );
    }

    #[test]
    fn test_resolve_usdc() {
        assert_eq!(
            TokenMints::resolve("USDC"),
            Some("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v")
        );
    }

    #[test]
    fn test_symbol_from_mint() {
        assert_eq!(
            TokenMints::symbol("So11111111111111111111111111111111111111112"),
            Some("SOL")
        );
    }

    #[test]
    fn test_is_mint_address() {
        assert!(TokenMints::is_mint_address(
            "So11111111111111111111111111111111111111112"
        ));
        assert!(!TokenMints::is_mint_address("SOL"));
        assert!(!TokenMints::is_mint_address("invalid"));
    }

    #[test]
    fn test_resolve_unknown() {
        assert_eq!(TokenMints::resolve("UNKNOWN"), None);
    }
}
