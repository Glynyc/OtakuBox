//! DLsite: metadata and covers from the public product endpoint, and the purchase list from
//! DLsite Play, one request at a time.

pub mod client;
pub mod parse;
pub mod play;
pub mod purchase;
pub mod queue;

/// The public product endpoint (found through dlsite-async). `maniax` answers for every store
/// section. No cookies are sent.
pub fn product_url(code: &str, locale: &str) -> String {
    format!("https://www.dlsite.com/maniax/api/=/product.json?workno={code}&locale={locale}")
}
